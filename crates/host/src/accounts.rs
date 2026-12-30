//! The accounts that the user plays with, kept once for every plugin.
//!
//! Plugins read them through a contract that BakingCore provides itself, so their
//! manifest has to mention it. An account comes by itself only when it is certain.
//! Otherwise the user is asked. What they removed never comes back by itself.

use std::sync::{Arc, LazyLock};

use bakingcore::{
    Sources, SubscribeOptions, Update,
    model::{GameState, Perspective, SourceId},
};
use bakingcore_api::{
    names::{ItemId, Name},
    rpc::{Role, RpcError, code, params},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    package::{LoadedContract, mismatch},
    shared::Shared,
    store::StoreError,
};

/// The length of every Steam identifier. Those of the simulator are shorter.
const STEAM_LENGTH: usize = 17;
const LEARN_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// The name that BakingCore goes by, as the provider of its own contracts. No
/// plugin can provide them too.
pub(crate) static CORE: LazyLock<Name> = LazyLock::new(|| constant("baking.core"));
pub(crate) static CONTRACT: LazyLock<Arc<LoadedContract>> = LazyLock::new(|| {
    let text = include_str!("../assets/accounts.json");
    let contract = LoadedContract::built_in(text);
    Arc::new(contract.expect("a constant that the tests read"))
});
static LIST: LazyLock<ItemId> = LazyLock::new(|| constant("baking.accounts@1/list"));

fn constant<T: std::str::FromStr<Err: std::fmt::Debug>>(text: &str) -> T {
    text.parse().expect("a constant that the tests read")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// `Platform|Uid`, as the game writes it.
    pub id: String,
    /// The last name known.
    #[serde(default)]
    pub name: Option<String>,
}

/// What a plugin asks the user to confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountProposal {
    pub plugin: Name,
    pub account: Account,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Accounts {
    pub mine: Vec<Account>,
    /// The user said that these are of someone else.
    pub removed: Vec<Account>,
    pub proposed: Vec<AccountProposal>,
}

/// Leaves out the last part, which tells apart those who share a screen. Gives
/// `None` for a bot, and for a guest who plays under the account of another.
fn identifier(id: &str) -> Option<String> {
    let mut parts = id.split('|');
    let (platform, uid) = (parts.next()?, parts.next()?);
    let is_word = |text: &str| {
        (1..=64).contains(&text.len())
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    let is_first = parts.next().is_none_or(|part| part == "0") && parts.next().is_none();
    let is_someone = uid.bytes().any(|b| b != b'0');
    (is_word(platform) && is_word(uid) && is_first && is_someone)
        .then(|| format!("{platform}|{uid}"))
}

fn is_simulated(id: &str) -> bool {
    id.strip_prefix("Steam|")
        .is_some_and(|uid| uid.len() != STEAM_LENGTH)
}

/// The account that plays on the PC of this game, once the game says who it is.
fn playing(state: &GameState) -> Option<Account> {
    let current = state.current.as_ref()?;
    if current.perspective != Perspective::Player || current.saved_replay.is_some() {
        return None;
    }
    let shortcut = current.local_player?;
    let mut players = current.players.iter();
    let player = players.find(|player| player.shortcut == shortcut)?;
    Some(Account {
        id: identifier(&player.id)?,
        name: Some(player.name.clone()).filter(|name| !name.is_empty()),
    })
}

impl Shared {
    pub(crate) fn accounts(&self) -> Result<Accounts, StoreError> {
        let (mine, removed) = self.registry.accounts()?;
        let state = self.lock();
        let proposed = state.proposed_accounts.iter();
        let proposed = proposed.map(|(plugin, account)| AccountProposal {
            plugin: plugin.clone(),
            account: account.clone(),
        });
        Ok(Accounts {
            mine,
            removed,
            proposed: proposed.collect(),
        })
    }

    /// Tells the plugins and the app.
    pub(crate) fn publish_accounts(&self) -> Result<(), StoreError> {
        let (mine, removed) = self.registry.accounts()?;
        let value = Arc::new(json!({ "mine": mine, "removed": removed }));
        self.data(&LIST, |data| data.send_replace(Some(value)));
        self.changed();
        Ok(())
    }

    /// Adds an account that is certainly the user's, unless they removed it.
    fn add_account(&self, account: &Account) -> Result<(), StoreError> {
        if is_simulated(&account.id) && !self.simulated_accounts {
            return Ok(());
        }
        if self.registry.add_account(account)? {
            self.publish_accounts()?;
        }
        Ok(())
    }

    /// The user says whether an account is theirs.
    pub(crate) fn decide_account(&self, account: &Account, mine: bool) -> Result<(), StoreError> {
        self.registry.decide_account(account, mine)?;
        self.publish_accounts()
    }

    /// The user answers what a plugin proposed. A refusal keeps nothing, since the
    /// account may be proposed again after a wrong click.
    pub(crate) fn answer_account(&self, plugin: &Name, yes: bool) -> Result<(), StoreError> {
        let account = self.lock().proposed_accounts.remove(plugin);
        match account {
            Some(account) if yes => self.decide_account(&account, true),
            _ => {
                self.changed();
                Ok(())
            }
        }
    }

    /// Answers a call to the contract.
    pub(crate) fn call_accounts(
        &self,
        plugin: &Name,
        role: Role,
        item: &ItemId,
        input: Value,
    ) -> Result<Value, RpcError> {
        let schema = CONTRACT.inputs.get(&item.item).ok_or_else(|| {
            RpcError::new(
                code::UNKNOWN_ITEM,
                format!("the contract has no function `{item}`"),
            )
        })?;
        let is_adding = item.item == "add";
        if role == Role::Scene || (is_adding && role != Role::Logic) {
            return Err(RpcError::new(
                code::FORBIDDEN,
                format!("{item} is not open to this page"),
            ));
        }
        if let Some(problem) = mismatch(schema, &input) {
            return Err(RpcError::new(
                code::CONTRACT,
                format!("input of {item}: {problem}"),
            ));
        }
        let Account { id, name } = params(input)?;
        let id = identifier(&id).ok_or_else(|| {
            RpcError::new(
                code::INVALID_PARAMS,
                format!("`{id}` is not the account of a player"),
            )
        })?;
        let account = Account { id, name };
        let done = if is_adding {
            self.add_account(&account)
        } else {
            self.propose_account(plugin, account)
        };
        done.map_err(|error| RpcError::new(code::INTERNAL, error.to_string()))?;
        Ok(Value::Null)
    }

    fn propose_account(&self, plugin: &Name, account: Account) -> Result<(), StoreError> {
        let (mine, _) = self.registry.accounts()?;
        if mine.iter().any(|a| a.id.eq_ignore_ascii_case(&account.id)) {
            return Ok(());
        }
        // One for each plugin, so that none can cover the app with questions.
        self.lock()
            .proposed_accounts
            .insert(plugin.clone(), account);
        self.changed();
        Ok(())
    }

    /// Adds whoever plays on this PC, until the app closes.
    pub(crate) async fn learn_accounts(self: Arc<Self>) {
        let mut updates = self.core.subscribe(SubscribeOptions {
            sources: Sources::Only(SourceId::local()),
            state_interval: LEARN_EVERY,
            raw: false,
        });
        let mut last = None;
        while let Some(update) = updates.next().await {
            let Update::State { state, .. } = update else {
                continue;
            };
            let account = playing(&state);
            if account.is_none() || account == last {
                continue;
            }
            if let Some(account) = &account
                && let Err(error) = self.add_account(account)
            {
                tracing::error!(%error, "the account of the player cannot be kept");
            }
            last = account;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constants_are_valid() {
        assert_eq!(CONTRACT.contract.id(), LIST.contract);
        assert!(CONTRACT.data.contains_key(&LIST.item));
        assert_eq!(CORE.as_str(), "baking.core");
    }

    #[test]
    fn tells_accounts_from_bots_and_guests() {
        let is = |id: &str, wanted: Option<&str>| assert_eq!(identifier(id).as_deref(), wanted);
        is("Epic|ab12|0", Some("Epic|ab12"));
        is("PS4|123456789", Some("PS4|123456789"));
        for nobody in [
            "Unknown|0|0",
            "",
            "Epic",
            "Epic|",
            "|1",
            "Epic|ab12|1",
            "Epic|a b",
        ] {
            is(nobody, None);
        }
        assert!(is_simulated("Steam|1001"));
        assert!(!is_simulated("Steam|76561198000000000"));
    }
}
