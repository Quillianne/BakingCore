<script lang="ts">
  import { app } from "../lib/app.svelte";

  interface Props {
    /** Such as `Control+Shift+KeyO`, or nothing. */
    value: string | null;
    label: string;
    onchange: (value: string) => void;
  }
  let { value, label, onchange }: Props = $props();

  let listening = $state(false);

  const MODIFIERS = ["Control", "Alt", "Shift", "Meta"];

  /**
   * macOS finds a shortcut by the place of its key, named after a QWERTY keyboard.
   * The other systems find it by the letter written on it.
   */
  const byPlace = $derived(app.system === "macos");
  /** For macOS, what is written on the keys that were pressed. */
  let letters = $state.raw(new Map<string, string>());
  function name(key: string): string {
    const isMac = app.system === "macos";
    const french = app.locale === "fr";
    switch (key.toLowerCase()) {
      case "control":
        return "Ctrl";
      case "shift":
        return french ? "Maj" : "Shift";
      case "alt":
        return isMac ? "Option" : "Alt";
      case "meta":
        return isMac ? "Cmd" : french ? "Touche Windows" : "Windows key";
      default:
        return letters.get(key) ?? key.replace(/^(Key|Digit)/, "");
    }
  }

  function listen(event: MouseEvent & { currentTarget: HTMLElement }) {
    // On macOS, a click alone does not give the keyboard to a button.
    event.currentTarget.focus();
    listening = true;
  }

  function press(event: KeyboardEvent) {
    if (!listening) return;
    event.preventDefault();
    if (event.key === "Escape") {
      listening = false;
      return;
    }
    if (MODIFIERS.includes(event.key) || event.repeat) return;
    listening = false;
    let key = event.code;
    if (byPlace && /^\p{L}$/u.test(event.key)) {
      letters = new Map(letters).set(key, event.key.toUpperCase());
    } else if (!byPlace && /^[a-z]$/i.test(event.key)) {
      key = `Key${event.key.toUpperCase()}`;
    }
    const held = [
      event.ctrlKey && "Control",
      event.altKey && "Alt",
      event.shiftKey && "Shift",
      event.metaKey && "Meta",
    ].filter(Boolean);
    onchange([...held, key].join("+"));
  }
</script>

<button
  class={["button", { listening }]}
  aria-label={label}
  onclick={listen}
  onkeydown={press}
  onblur={() => (listening = false)}
>
  {#if listening}
    {app.t.inGame.shortcutPress}
  {:else if value === null}
    {app.t.shortcuts.choose}
  {:else}
    {value.split("+").map(name).join(" + ")}
  {/if}
</button>

<style>
  .button {
    min-width: 150px;
  }

  .listening {
    border-color: var(--accent);
  }
</style>
