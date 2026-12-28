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
    width: 42px;
    height: 24px;
    padding: 3px;
    border: 0;
    border-radius: 12px;
    background: var(--line);
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  span {
    display: block;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--soft);
  }

  [aria-checked="true"] {
    background: var(--accent);
  }

  [aria-checked="true"] span {
    margin-left: 18px;
    background: var(--on-accent);
  }

  @media (prefers-reduced-motion: no-preference) {
    span {
      transition: margin 120ms;
    }
  }
</style>
