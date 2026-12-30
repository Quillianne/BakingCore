<script lang="ts" generics="Value extends string">
  interface Props {
    label: string;
    value: Value;
    choices: [value: Value, text: string][];
    onchange: (value: Value) => void;
  }
  let { label, value, choices, onchange }: Props = $props();
</script>

<div role="group" aria-label={label}>
  {#each choices as [choice, text] (choice)}
    <button class="button" aria-pressed={choice === value} onclick={() => onchange(choice)}>
      {text}
    </button>
  {/each}
</div>

<style>
  div {
    display: flex;
    flex-wrap: wrap;
  }
</style>
