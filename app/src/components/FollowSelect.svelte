<script lang="ts">
  import { app, LOCAL } from "../lib/app.svelte";

  interface Props {
    /** The game followed, or the main one. */
    source: string | null;
    onchange: (source: string | null) => void;
  }
  let { source, onchange }: Props = $props();

  const t = $derived(app.t.overlays);
  const MAIN = "";
  // The chosen PC may no longer be followed.
  const choices = $derived([
    ...new Set([LOCAL, ...app.sources.map(({ id }) => id), ...(source === null ? [] : [source])]),
  ]);
</script>

<select
  aria-label={t.follows}
  value={source ?? MAIN}
  onchange={(event) => onchange(event.currentTarget.value || null)}
>
  <option value={MAIN}>{t.mainMatch} ({app.pcInText(app.main)})</option>
  {#each choices as id (id)}<option value={id}>{t.alwaysOn(app.pcInText(id))}</option>{/each}
</select>
