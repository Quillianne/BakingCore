<script lang="ts">
  interface Tool {
    key: string;
    text: string;
    current: boolean;
    open: () => void;
  }
  let { tools, label }: { tools: Tool[]; label: string } = $props();

  /** What there is, and what the tools ask for side by side. */
  let room = $state(0);
  let needed = $state(0);
  const fits = $derived(needed <= room);
  const current = $derived(tools.find((tool) => tool.current));
</script>

<div class="tools" bind:clientWidth={room}>
  <!-- Always there, so that its width is known. -->
  <div class={["tabs", { hidden: !fits }]} inert={!fits} bind:offsetWidth={needed}>
    {#each tools as { key, text, current, open } (key)}
      <button class="link" aria-current={current ? "page" : undefined} onclick={open}>{text}</button>
    {/each}
  </div>
  {#if !fits}
    <select
      class={{ current }}
      aria-label={label}
      value={current?.key ?? ""}
      onchange={(event) => tools.find(({ key }) => key === event.currentTarget.value)?.open()}
    >
      <option value="" disabled hidden>{label}</option>
      {#each tools as { key, text } (key)}<option value={key}>{text}</option>{/each}
    </select>
  {/if}
</div>

<style>
  .tools {
    position: relative;
    display: flex;
    flex: 1;
    align-items: center;
    min-width: 0;
    overflow: hidden;
  }

  .tabs {
    display: flex;
    flex: none;
    align-self: stretch;
    width: max-content;
  }

  .hidden {
    position: absolute;
    visibility: hidden;
  }

  .link:not(:hover, [aria-current]) {
    color: var(--soft);
  }

  select {
    min-width: 0;
    background-color: transparent;
  }

  select.current {
    background-color: var(--ground);
  }
</style>
