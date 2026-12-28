<script lang="ts">
  import { app } from "../lib/app.svelte";
  import type { Allowed } from "../lib/types";
  import Switch from "./Switch.svelte";

  interface Props {
    allowed: Allowed;
    /** Those to offer, in order. */
    choices?: (keyof Allowed)[];
    onchange: (allowed: Allowed) => void;
  }
  let {
    allowed,
    choices = ["followGame", "shareGame", "acceptCommands"],
    onchange,
  }: Props = $props();

  const t = $derived(app.t.pcs.allow);
</script>

{#each choices as choice (choice)}
  {#if choice !== "acceptCommands" || allowed.shareGame}
    <div class="choice">
      <div>
        {t[choice]}
        {#if choice === "acceptCommands"}<p class="soft">{t.acceptCommandsText}</p>{/if}
      </div>
      <Switch
        checked={allowed[choice]}
        label={t[choice]}
        onchange={(checked) => onchange({ ...allowed, [choice]: checked })}
      />
    </div>
  {/if}
{/each}

<style>
  .choice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
  }

  p {
    font-size: 13px;
  }
</style>
