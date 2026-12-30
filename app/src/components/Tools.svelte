<script lang="ts">
  import Icon from "./Icon.svelte";

  interface Tool {
    key: string;
    text: string;
    current: boolean;
    open: () => void;
  }
  /** `more` names the list of those that do not fit. */
  let { tools, label, more }: { tools: Tool[]; label: string; more: string } = $props();

  /** The widest that the list of the others gets. */
  const REST = 130;

  let room = $state(0);
  /** What each tool asks for, side by side. */
  let widths = $state<number[]>([]);
  const count = $derived.by(() => {
    const ends: number[] = [];
    for (const index of tools.keys()) ends.push((ends.at(-1) ?? 0) + (widths[index] ?? 0));
    if ((ends.at(-1) ?? 0) <= room) return tools.length;
    return ends.filter((end) => end + REST <= room).length;
  });
  const rest = $derived(tools.slice(count));
  const current = $derived(rest.find((tool) => tool.current));
</script>

<div class="tools" role="group" aria-label={label} bind:clientWidth={room}>
  <!-- All of them, so that their widths are known. -->
  <div class="measure" aria-hidden="true">
    {#each tools as { key, text }, index (key)}
      <span class="link" bind:offsetWidth={widths[index]}>{text}</span>
    {/each}
  </div>
  {#each tools.slice(0, count) as { key, text, current, open } (key)}
    <button class="link" aria-current={current ? "page" : undefined} onclick={open}>{text}</button>
  {/each}
  {#if rest.length > 0}
    <!-- The list lies over the word, since it would be as wide as its longest line. -->
    <div class={["link", "more", { current }]} style:max-width="{REST}px">
      <span>{current?.text ?? more}</span><Icon name="down" size={12} />
      <select
        aria-label={more}
        value={current?.key ?? ""}
        onchange={(event) => rest.find(({ key }) => key === event.currentTarget.value)?.open()}
      >
        <option value="" disabled hidden>{more}</option>
        {#each rest as { key, text } (key)}<option value={key}>{text}</option>{/each}
      </select>
    </div>
  {/if}
</div>

<style>
  .tools {
    position: relative;
    display: flex;
    flex: 1;
    align-items: stretch;
    min-width: 0;
    overflow: hidden;
  }

  .measure {
    position: absolute;
    display: flex;
    width: max-content;
    visibility: hidden;
  }

  .link:not(:hover, [aria-current], .current) {
    color: var(--soft);
  }

  .more {
    position: relative;
    flex: 0 1 auto;
    min-width: 0;
    gap: 6px;
  }

  .more.current {
    background: var(--ground);
  }

  .more:has(:focus-visible) {
    outline: 2px solid var(--accent-text);
    outline-offset: -2px;
  }

  .more span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .more select {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    opacity: 0;
    cursor: pointer;
  }
</style>
