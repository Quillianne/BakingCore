<script lang="ts">
  interface Props {
    checked: boolean;
    label: string;
    disabled?: boolean;
    onchange: (checked: boolean) => void;
  }
  let { checked, label, disabled = false, onchange }: Props = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  {disabled}
  onclick={() => onchange(!checked)}
>
  <span></span>
</button>

<style>
  button {
    flex: none;
    width: 52px;
    height: 28px;
    padding: 4px;
    border: 0;
    background: var(--line);
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  span {
    display: block;
    width: 20px;
    height: 20px;
    background: var(--ground);
  }

  [aria-checked="true"] {
    background: var(--accent);
  }

  [aria-checked="true"] span {
    margin-left: 24px;
    background: var(--ink);
  }

  @media (prefers-reduced-motion: no-preference) {
    span {
      transition: margin 120ms;
    }
  }
</style>
