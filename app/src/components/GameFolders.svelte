<script lang="ts">
  import { app } from "../lib/app.svelte";

  const windows = $derived(app.system === "windows");
  const folders = $derived(
    windows
      ? {
          "Epic Games": "C:\\Program Files\\Epic Games\\rocketleague",
          Steam: "C:\\Program Files (x86)\\Steam\\steamapps\\common\\rocketleague",
        }
      : {
          Steam: "~/.local/share/Steam/steamapps/common/rocketleague",
          Heroic: "~/Games/Heroic/rocketleague",
        },
  );
  /** Where a long path can go to the next line. */
  const parts = (folder: string) => folder.split(/(?<=[\\/])/);
</script>

<!-- Where the game often is, for who has to choose its folder. -->
<div>
  <dl>
    {#each Object.entries(folders) as [launcher, folder] (launcher)}
      <dt>{launcher}</dt>
      <dd class="selectable">{#each parts(folder) as part}{part}<wbr />{/each}</dd>
    {/each}
  </dl>
  {#if windows}<p>{app.t.setup.missingDocuments}</p>{/if}
</div>

<style>
  div {
    width: 100%;
  }

  dl,
  dd {
    margin: 0;
  }

  dd {
    margin-bottom: 6px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  p {
    max-width: 60ch;
    margin-top: 10px;
  }
</style>
