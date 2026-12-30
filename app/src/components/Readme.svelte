<script lang="ts">
  import { api } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import type { Readme, TextBlock, TextSpan } from "../lib/types";
  import Dialog from "./Dialog.svelte";

  /**
   * What a stranger wrote. Everything goes through the elements below, as text:
   * `{@html}` must never be used here.
   */
  let { readme }: { readme: Readme } = $props();

  /** The link that was pressed. */
  let address = $state<string | null>(null);
  const t = $derived(app.t.catalog);
  /** The page already has the name of the plugin as its title. */
  const blocks = $derived.by(() => {
    const [first, ...others] = readme.blocks;
    return first?.type === "heading" && first.level === 1 ? others : readme.blocks;
  });

  const picture = (name: string) =>
    Object.hasOwn(readme.pictures, name) ? readme.pictures[name] : undefined;
</script>

{#snippet spans(content: TextSpan[])}
  {#each content as span}
    {#if span.type === "text"}{span.text}
    {:else if span.type === "code"}<code>{span.text}</code>
    {:else if span.type === "strong"}<strong>{@render spans(span.content)}</strong>
    {:else if span.type === "emphasis"}<em>{@render spans(span.content)}</em>
    {:else if span.type === "struck"}<s>{@render spans(span.content)}</s>
    {:else if span.type === "lineBreak"}<br />
    {:else if span.type === "picture"}
      {#if picture(span.name)}<img src={picture(span.name)} alt={span.text} />
      {:else}<span class="soft">{span.text}</span>{/if}
    {:else}<span
        class="link"
        role="link"
        tabindex="0"
        title={span.address}
        onclick={() => (address = span.address)}
        onkeydown={(event) => event.key === "Enter" && (address = span.address)}
        >{@render spans(span.content)}</span
      >{/if}
  {/each}
{/snippet}

{#snippet list(items: TextBlock[][])}
  {#each items as item}<li>{@render all(item)}</li>{/each}
{/snippet}

{#snippet all(blocks: TextBlock[])}
  {#each blocks as block}
    {#if block.type === "heading"}
      {#if block.level < 3}<h2>{@render spans(block.content)}</h2>
      {:else}<h3>{@render spans(block.content)}</h3>{/if}
    {:else if block.type === "paragraph"}<p>{@render spans(block.content)}</p>
    {:else if block.type === "code"}<pre>{block.text}</pre>
    {:else if block.type === "quote"}<blockquote>{@render all(block.blocks)}</blockquote>
    {:else if block.type === "list"}
      {#if block.start === null}<ul>{@render list(block.items)}</ul>
      {:else}<ol start={block.start}>{@render list(block.items)}</ol>{/if}
    {:else if block.type === "table"}
      <div class="table">
        <table>
          <thead>
            <tr>{#each block.head as cell}<th>{@render spans(cell)}</th>{/each}</tr>
          </thead>
          <tbody>
            {#each block.rows as row}
              <tr>{#each row as cell}<td>{@render spans(cell)}</td>{/each}</tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else}<hr />{/if}
  {/each}
{/snippet}

<div class="readme selectable">{@render all(blocks)}</div>

{#if address !== null}
  {const target = $derived(address)}
  <Dialog
    title={t.linkTitle}
    confirm={t.linkOpen}
    onconfirm={() => app.attempt(() => api.openLink(target))}
    onclose={() => (address = null)}
  >
    <p class="soft">{t.linkText}</p>
    <p class="address selectable">{target}</p>
  </Dialog>
{/if}

<style>
  .readme {
    overflow-wrap: anywhere;
  }

  .readme :global(:is(p, ul, ol, pre, blockquote, .table, hr)) {
    margin: 0 0 12px;
  }

  .readme :global(:is(ul, ol)) {
    padding-left: 22px;
  }

  .readme :global(li > :is(p, ul, ol, .table)) {
    margin-bottom: 4px;
  }

  .readme > :global(:last-child) {
    margin-bottom: 0;
  }

  h2,
  h3 {
    margin: 24px 0 8px;
  }

  h3 {
    font-size: 16px;
    font-weight: 600;
  }

  .readme > :global(:first-child) {
    margin-top: 0;
  }

  img {
    max-width: 100%;
    max-height: 480px;
    border-radius: 8px;
    vertical-align: middle;
  }

  code,
  pre {
    border-radius: 4px;
    background: var(--raised);
    font: 13px/1.5 ui-monospace, Consolas, monospace;
  }

  code {
    padding: 1px 5px;
  }

  pre {
    padding: 12px;
    overflow-x: auto;
    overflow-wrap: normal;
  }

  blockquote {
    padding-left: 14px;
    border-left: 3px solid var(--line);
    color: var(--soft);
  }

  .table {
    overflow-x: auto;
  }

  table {
    border-collapse: collapse;
    font-size: 14px;
  }

  th,
  td {
    padding: 6px 12px;
    border: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
    overflow-wrap: normal;
  }

  hr {
    border: 0;
    border-top: 1px solid var(--line);
  }

  strong,
  th {
    font-weight: 600;
  }

  .link {
    color: var(--accent);
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }

  .address {
    overflow-wrap: anywhere;
    font-weight: 500;
  }
</style>
