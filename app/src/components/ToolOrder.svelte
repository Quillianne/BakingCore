<script lang="ts">
  import { tick } from "svelte";
  import { app, toolKey, type PageOfPlugin } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";

  /** The order of the tools in the menu, which the user chooses. */
  const t = $derived(app.t.toolOrder);

  async function move(button: HTMLButtonElement, tool: PageOfPlugin, by: -1 | 1) {
    void app.moveTool(tool, by);
    // The line may have been taken out and put back.
    await tick();
    button.focus();
  }
</script>

<section class="card part" id="tools">
  <h2>{t.title}</h2>
  <p class="soft">{t.intro}</p>
  <ol>
    {#each app.tools as tool, index (toolKey(tool))}
      {const title = $derived(app.inLanguage(tool.page.title))}
      <li>
        <span class="name">{title}</span>
        <button
          class="button icon"
          disabled={index === 0}
          aria-label={t.before(title)}
          title={t.before(title)}
          onclick={(event) => move(event.currentTarget, tool, -1)}
        >
          <Icon name="up" size={14} />
        </button>
        <button
          class="button icon"
          disabled={index === app.tools.length - 1}
          aria-label={t.after(title)}
          title={t.after(title)}
          onclick={(event) => move(event.currentTarget, tool, 1)}
        >
          <Icon name="down" size={14} />
        </button>
      </li>
    {/each}
  </ol>
</section>

<style>
  ol {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  p {
    font-size: 13px;
  }
</style>
