<script lang="ts">
  interface Props {
    src: string;
    title: string;
    hidden?: boolean;
  }
  let { src, title, hidden = false }: Props = $props();
</script>

<!--
  Comes from the local server, so it is a foreign page for the app: Tauri
  gives it no command, and it cannot replace the page around it.
-->
<iframe
  {src}
  {title}
  {hidden}
  sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-modals allow-downloads"
  allow="clipboard-write; fullscreen"
></iframe>

<style>
  /* A page that chooses no colour expects black on white. */
  iframe {
    flex: 1;
    width: 100%;
    min-height: 0;
    border: 0;
    background: white;
  }

  iframe[hidden] {
    display: none;
  }
</style>
