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
    width: 34px;
    height: 18px;
    padding: 3px;
    border: 0;
    background: var(--off);
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  span {
    display: block;
    width: 12px;
    height: 12px;
    background: var(--ground);
  }

  [aria-checked="true"] {
    background: var(--accent);
  }

  [aria-checked="true"] span {
    margin-left: 16px;
    background: var(--ink);
  }

  @media (prefers-reduced-motion: no-preference) {
    span {
      transition: margin 120ms;
    }
  }
</style>
