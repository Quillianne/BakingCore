<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../lib/app.svelte";
  import Notice from "./Notice.svelte";

  interface Props {
    title: string;
    confirm: string;
    /** Instead of "Cancel". */
    cancel?: string;
    danger?: boolean;
    disabled?: boolean;
    children: Snippet;
    /** The dialog stays open if this gives `false`. */
    onconfirm: () => Promise<unknown>;
    onclose: () => void;
    /** After a success, instead of `onclose`. */
    onconfirmed?: () => void;
  }
  let {
    title,
    confirm,
    cancel,
    danger = false,
    disabled = false,
    children,
    onconfirm,
    onclose,
    onconfirmed = onclose,
  }: Props = $props();

  let busy = $state(false);

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
    app.inDialog = true;
    return () => (app.inDialog = false);
  }

  async function accept() {
    busy = true;
    app.dismiss();
    const done = await onconfirm();
    busy = false;
    if (done !== false) onconfirmed();
  }
</script>

<dialog
  aria-labelledby="dialog-title"
  {@attach open}
  oncancel={(event) => {
    event.preventDefault();
    if (!busy) onclose();
  }}
>
  <h2 id="dialog-title">{title}</h2>
  <div class="body stack">{@render children()}</div>
  <footer>
    <button class="button" disabled={busy} onclick={onclose}>{cancel ?? app.t.common.cancel}</button>
    <button class={["button", danger ? "danger" : "main"]} disabled={busy || disabled} onclick={accept}>
      {confirm}
    </button>
  </footer>
  <Notice />
</dialog>

<style>
  dialog {
    width: min(440px, calc(100vw - 48px));
    max-height: calc(100vh - 48px);
    --button: var(--surface);
    padding: 20px 22px;
    border: 0;
    background: var(--ground);
    color: inherit;
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.7);
  }

  h2 {
    font-size: 20px;
  }

  .body {
    margin: 8px 0 18px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
</style>
