<script lang="ts">
  import type { Snippet } from "svelte";
  import { app } from "../lib/app.svelte";

  interface Props {
    title: string;
    confirm: string;
    danger?: boolean;
    children: Snippet;
    onconfirm: () => Promise<unknown>;
    onclose: () => void;
  }
  let { title, confirm, danger = false, children, onconfirm, onclose }: Props = $props();

  let busy = $state(false);

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }

  async function accept() {
    busy = true;
    await onconfirm();
    onclose();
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
    <button class="button" disabled={busy} onclick={onclose}>{app.t.common.cancel}</button>
    <button class={["button", danger ? "danger" : "main"]} disabled={busy} onclick={accept}>
      {confirm}
    </button>
  </footer>
</dialog>

<style>
  dialog {
    width: min(520px, calc(100vw - 48px));
    max-height: calc(100vh - 48px);
    padding: 24px;
    border: 1px solid var(--line);
    border-radius: 16px;
    background: var(--surface);
    color: inherit;
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.6);
  }

  .body {
    margin: 12px 0 24px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
  }
</style>
