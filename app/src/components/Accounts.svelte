<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { AccountView } from "../lib/types";

  const t = $derived(app.t.accounts);
  const decide = (id: string, mine: boolean) => app.attempt(() => api.decideAccount(id, mine));
</script>

{#snippet line(account: AccountView, mine: boolean)}
  {const name = $derived(app.accountName(account))}
  <li>
    <div>
      <span class="name">{name}</span>
      <span class="soft">{app.platformName(account)}</span>
    </div>
    <button
      class="button"
      aria-label={mine ? t.removeLabel(name) : t.restoreLabel(name)}
      onclick={() => decide(account.id, !mine)}
    >
      {mine ? t.remove : t.restore}
    </button>
  </li>
{/snippet}

<section class="card stack" id="accounts">
  <h2>{t.title}</h2>
  <p class="soft">{t.intro}</p>
  {#if app.accounts.mine.length > 0}
    <ul>
      {#each app.accounts.mine as account (account.id)}{@render line(account, true)}{/each}
    </ul>
  {:else}
    <p>{t.empty}</p>
  {/if}
  <p class="soft">{t.howTo}</p>
  {#if app.accounts.removed.length > 0}
    <div>
      <h3>{t.removed}</h3>
      <p class="soft">{t.removedText}</p>
    </div>
    <ul>
      {#each app.accounts.removed as account (account.id)}{@render line(account, false)}{/each}
    </ul>
  {/if}
</section>

<style>
  ul {
    display: grid;
    gap: 10px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
  }

  .name {
    margin-right: 8px;
    font-weight: 500;
    overflow-wrap: anywhere;
  }

  h3 {
    font-size: 15px;
    font-weight: 600;
  }

  p.soft {
    font-size: 14px;
  }
</style>
