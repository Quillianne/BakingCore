<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import Dialog from "./Dialog.svelte";

  /** A plugin found an account that may be the user's. Never asked during a match. */
  const waiting = $derived(app.accounts.proposed[0]);
  const t = $derived(app.t.accounts.proposal);
  /** Only one dialog at a time. */
  let open = $state(false);

  $effect(() => {
    if (!waiting || app.isPlaying) open = false;
    else if (!app.inDialog) open = true;
  });
</script>

{#if waiting && open}
  {const { plugin, account } = $derived(waiting)}
  {#key `${plugin}/${account.id}`}
    <Dialog
      title={t.title(app.accountName(account))}
      confirm={t.confirm}
      cancel={t.refuse}
      onconfirm={() => app.attempt(() => api.answerAccount(plugin, true))}
      onclose={() => app.attempt(() => api.answerAccount(plugin, false))}
      onconfirmed={() => {}}
    >
      <p>{t.text(app.plugin(plugin)?.details.name ?? plugin, app.platformName(account))}</p>
    </Dialog>
  {/key}
{/if}
