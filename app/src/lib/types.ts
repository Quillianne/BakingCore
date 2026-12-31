// Written by src-tauri/src/types.rs. Do not edit.

import type { GameEvent, GameState, SourceInfo } from "../../../sdk/typescript/src/rl.ts";

/**
 * Everything the interface shows when it opens.
 */
export type Overview = { version: string, system: string, 
/**
 * Why there are no plugins, if the app could not start.
 */
problem: Problem | null, settings: Settings, games: Array<GameView>, 
/**
 * The games that can be followed, here and on other PCs.
 */
sources: Array<SourceInfo>, 
/**
 * Absent if the app could not start.
 */
pcs: Pcs | null, 
/**
 * The window that shows a scene above the game.
 */
inGame: InGame, simulation: Simulation | null, 
/**
 * Matches that can be simulated.
 */
scenarios: Array<string>, plugins: Array<PluginView>, catalog: CatalogView, accounts: AccountsView, journal: Array<Entry>, update: UpdateView, };

/**
 * What changes afterwards.
 */
export type News = { "type": "game", "data": GameView } | { "type": "event", "data": EventView } | { "type": "plugins", "data": Array<PluginView> } | { "type": "catalog", "data": CatalogView } | { "type": "accounts", "data": AccountsView } | { "type": "sources", "data": Array<SourceInfo> } | { "type": "pcs", "data": Pcs | null } | { "type": "nearby", "data": Array<NearbyPc> } | { "type": "inGame", "data": InGame } | { "type": "inGameSettings", "data": InGameSettings } | { "type": "journal", "data": Array<Entry> } | { "type": "update", "data": UpdateView } | { "type": "installations", "data": Array<Installation> } | { "type": "downloaded", "data": boolean } | { "type": "linkFailed" } | { "type": "openPanel", "data": PanelId };

/**
 * The state of one of the games.
 */
export type GameView = { source: string, state: GameState, };

/**
 * What happened in one of the games.
 */
export type EventView = { source: string, event: GameEvent, };

export type Simulation = { scenario: string, speed: number, };

/**
 * A plugin, installed or about to be.
 */
export type PluginDetails = { id: string, name: string, version: string, description: string, author: string, license: string, 
/**
 * What it says it uses on the computer, and why.
 */
access: Array<Access>, 
/**
 * It has a program of its own, and not only pages.
 */
hasProcess: boolean, pages: Array<PageView>, 
/**
 * Contracts it needs.
 */
uses: Array<UseView>, };

export type Access = { what: string, why: string, };

export type UseView = { contract: string, version: string, optional: boolean, };

export type PageView = { name: string, title: string | Record<string, string>, kind: PageKindView, 
/**
 * What the user made of a scene, in an editor for example. These are what
 * to offer for OBS, rather than the scene itself.
 */
variants: Array<VariantView>, 
/**
 * The links that the user added to a scene, and the main ones that follow a
 * game of their own.
 */
links: Array<LinkView>, 
/**
 * Without variants, there is nothing to offer.
 */
onlyVariants: boolean, 
/**
 * The user can delete its variants from the app.
 */
removable: boolean, 
/**
 * The panel where the user edits this scene.
 */
editor: string | null, };

export type PageKindView = "panel" | "settings" | "scene";

export type VariantView = { id: string, title: string, };

/**
 * An address that shows a scene.
 */
export type LinkView = { 
/**
 * The main link of a scene has none.
 */
id: number | null, variant: string | null, 
/**
 * Empty for the main link.
 */
name: string, 
/**
 * The game that it follows, or else the main one.
 */
source: string | null, };

export type PluginView = { details: PluginDetails, enabled: boolean, 
/**
 * It comes from the catalogue. If not, nobody reviewed it.
 */
reviewed: boolean, 
/**
 * The newer version that the catalogue offers.
 */
update: string | null, status: StatusView, 
/**
 * What does not work, without preventing the rest.
 */
problems: Array<string>, shortcuts: Array<ShortcutView>, };

/**
 * A shortcut that works whichever window is in front.
 */
export type ShortcutView = { name: string, title: string | Record<string, string>, 
/**
 * Absent if the user wants none.
 */
keys: string | null, 
/**
 * The app listens to these keys. It cannot if something else uses them.
 */
works: boolean, };

/**
 * The plugins that someone reviewed.
 */
export type CatalogView = { 
/**
 * There is a catalogue to read.
 */
open: boolean, 
/**
 * What works on this computer. Absent if it was never read.
 */
offers: Array<OfferView> | null, };

/**
 * The game accounts that the user plays with.
 */
export type AccountsView = { mine: Array<AccountView>, 
/**
 * The user said that these are of someone else.
 */
removed: Array<AccountView>, 
/**
 * What plugins ask the user to confirm.
 */
proposed: Array<AccountProposalView>, };

export type AccountView = { 
/**
 * `Platform|Uid`, as the game writes it.
 */
id: string, 
/**
 * Absent until it is known.
 */
name: string | null, };

export type AccountProposalView = { plugin: string, account: AccountView, };

export type OfferView = { details: PluginDetails, 
/**
 * Where its source code is.
 */
repository: string, 
/**
 * Of all its versions, updates included. Absent if it is not known.
 */
downloads: number | null, 
/**
 * Digest of its picture, which `plugin_cover` gives. Absent if it has none.
 */
cover: string | null, };

/**
 * A README, ready to be shown.
 */
export type Readme = { blocks: Array<TextBlock>, 
/**
 * By the name that the text gives them, as `data:` addresses.
 */
pictures: { [key in string]: string }, };

export type TextBlock = { "type": "heading", level: number, content: Array<TextSpan>, } | { "type": "paragraph", content: Array<TextSpan>, } | { "type": "code", text: string, } | { "type": "quote", blocks: Array<TextBlock>, } | { "type": "list", 
/**
 * The first number, if the items have one.
 */
start: number | null, items: Array<Array<TextBlock>>, } | { "type": "table", head: Array<Array<TextSpan>>, rows: Array<Array<Array<TextSpan>>>, } | { "type": "rule" };

export type TextSpan = { "type": "text", text: string, } | { "type": "code", text: string, } | { "type": "strong", content: Array<TextSpan>, } | { "type": "emphasis", content: Array<TextSpan>, } | { "type": "struck", content: Array<TextSpan>, } | { "type": "link", address: string, content: Array<TextSpan>, } | { "type": "picture", name: string, text: string, } | { "type": "lineBreak" };

/**
 * What installing or updating a plugin will do.
 */
export type PlanView = { 
/**
 * The plugin that was asked for, then those it needs.
 */
install: Array<StepView>, 
/**
 * Installed plugins to turn on.
 */
enable: Array<string>, };

export type StepView = { details: PluginDetails, 
/**
 * The version it takes the place of.
 */
replaces: string | null, };

/**
 * A plugin in a file or a folder, to show before it is installed.
 */
export type ChosenView = { details: PluginDetails, reviewed: boolean, };

export type StatusView = { "type": "disabled" } | { "type": "missing", contract: string, version: string, } | { "type": "conflict", contract: string, with: string, } | { "type": "wrongSystem" } | { "type": "revoked", reason: string, } | { "type": "starting" } | { "type": "running" } | { "type": "restarting", reason: string, } | { "type": "failed", reason: string, };

export type Entry = { 
/**
 * Grows with each entry.
 */
number: number, 
/**
 * Milliseconds since the Unix epoch.
 */
at: number, level: EntryLevel, 
/**
 * The plugin concerned, if any.
 */
plugin: string | null, text: string, };

export type EntryLevel = "info" | "warning" | "error";

export type Installation = { folder: string, 
/**
 * The file that turns the API on.
 */
file: string | null, enabled: boolean, packetRate: number, 
/**
 * The original file was saved and can be put back.
 */
hasBackup: boolean, problem: Problem | null, };

/**
 * This PC and those linked to it.
 */
export type Pcs = { 
/**
 * Name of this PC, as the others see it.
 */
name: string, 
/**
 * The user stopped every connection. The PCs stay linked.
 */
paused: boolean, 
/**
 * From where other PCs can reach this one. Nothing is open without it.
 */
reach: Reach | null, 
/**
 * To type on the other PC.
 */
addresses: Array<string>, 
/**
 * Why the others cannot reach this PC, although it was asked.
 */
reachProblem: string | null, networks: Array<NetworkView>, 
/**
 * To type on the other PC too, while it is shown.
 */
code: PairingCode | null, linked: Array<Pc>, 
/**
 * PCs that plugins know. The user still has to type their code.
 */
suggested: Array<SuggestedPcView>, };

export type SuggestedPcView = { 
/**
 * Which plugin suggests it.
 */
plugin: string, name: string, address: string, };

export type Reach = { "type": "all" } | { "type": "tailscale" } | { "type": "network", name: string, };

export type NetworkView = { name: string, tailscale: boolean, };

export type PairingCode = { code: string, 
/**
 * Milliseconds since the Unix epoch.
 */
expiresAt: number, };

export type Pc = { id: string, 
/**
 * How its game is called among the others.
 */
source: string, name: string, 
/**
 * Without one, the other PC is the one that connects.
 */
address: string | null, allowed: Allowed, 
/**
 * The plugins of this PC that the user let it use, by their identifiers.
 */
plugins: Array<string>, 
/**
 * Those that it asks to install here, until the user chooses.
 */
proposed: Array<string>, status: PcStatus, };

/**
 * What this PC and another do for each other. Each decides for itself.
 */
export type Allowed = { 
/**
 * The other PC receives the match played here.
 */
shareGame: boolean, 
/**
 * It can also send commands to the game.
 */
acceptCommands: boolean, 
/**
 * This PC receives the match played there.
 */
followGame: boolean, };

export type PcStatus = { "type": "connected", 
/**
 * The other PC lets this one follow its match.
 */
sharesGame: boolean, 
/**
 * It also lets this one control its game.
 */
acceptsCommands: boolean, } | { "type": "waiting" } | { "type": "unreachable" } | { "type": "wrongPc" } | { "type": "forgotten" } | { "type": "wrongVersion" };

/**
 * A PC seen on the same network, not linked yet.
 */
export type NearbyPc = { id: string, name: string, address: string, };

export type UpdateView = { "type": "unsupported" } | { "type": "none" } | { "type": "available", version: string, } | { "type": "downloading", version: string, 
/**
 * Absent if the size is not known.
 */
percent: number | null, } | { "type": "installing", version: string, };

/**
 * How the window is doing.
 */
export type InGame = { place: Place, 
/**
 * The mouse goes to the scene rather than to the game.
 */
editing: boolean, 
/**
 * The menu is open, and has the mouse and the keyboard.
 */
menu: boolean, 
/**
 * The shortcut can be used. Another program may have taken it.
 */
shortcut: boolean, 
/**
 * Why the window cannot open, when `place` is `failed`.
 */
reason: string | null, };

export type Place = "off" | "noScene" | "starting" | "waiting" | "behind" | "shown" | "fullScreen" | "failed";

/**
 * What the user chose to show.
 */
export type InGameSettings = { 
/**
 * Only the menu is there without a scene.
 */
scene: SceneId | null, 
/**
 * The game that the scene shows. At first the one under the window, and the
 * main one if absent.
 */
source: string | null, 
/**
 * Opens the menu, and gives the hand back. Written as in web pages.
 */
shortcut: string, };

/**
 * What the menu shows.
 */
export type MenuView = { 
/**
 * `en` or `fr`.
 */
language: string, panels: Array<MenuPanel>, scenes: Array<MenuScene>, 
/**
 * The one above the game.
 */
scene: SceneId | null, 
/**
 * The last panel that a plugin wanted to show while the menu was open.
 */
wanted: WantedPanel | null, };

export type MenuPanel = { title: string | Record<string, string>, address: string, 
/**
 * It has no place among the tools: only its plugin opens it.
 */
isSettings: boolean, };

export type MenuScene = { id: SceneId, title: string | Record<string, string>, };

export type SceneId = { plugin: string, page: string, variant: string | null, };

export type WantedPanel = { address: string, 
/**
 * Tells apart two requests for the same panel.
 */
number: number, };

export type PanelId = { plugin: string, page: string, };

export type Settings = { language: Language, theme: Theme, 
/**
 * Closing the window leaves the app in the tray, so that plugins and the
 * pages open in OBS go on.
 */
keepRunning: boolean, 
/**
 * Where the game is, when the app does not find it by itself.
 */
gameFolder: string | null, 
/**
 * The game that plugins and links follow by default. That of this PC if
 * absent.
 */
mainGame: string | null, 
/**
 * The tools of the menu that the user put in order, as `plugin/page`. The
 * others come after.
 */
toolOrder: Array<string>, inGame: InGameSettings, };

export type Language = "system" | "english" | "french";

export type Theme = "system" | "dark" | "light";

/**
 * The interface explains `code` in the user's language. `detail` is technical
 * and stays in English.
 */
export type Problem = { code: Code, detail: string, };

export type Code = "portInUse" | "notStarted" | "notAPlugin" | "wrongApi" | "invalidPlugin" | "catalogUnreachable" | "catalogAltered" | "planChanged" | "planMissing" | "planConflict" | "notTheGame" | "noBackup" | "pcAddress" | "pcUnreachable" | "pcNotPairing" | "pcCodeRefused" | "pcItself" | "pcVersion" | "updateUnreachable" | "updateRefused" | "updateFailed" | "shortcut" | "file" | "other";
