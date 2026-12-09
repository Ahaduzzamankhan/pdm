<script lang="ts">
  import TitleBar from "../components/TitleBar.svelte";
  import Toolbar from "../components/Toolbar.svelte";
  import Sidebar from "../components/Sidebar.svelte";
  import StatusBar from "../components/StatusBar.svelte";
  import DownloadTable from "../features/downloads/DownloadTable.svelte";
  import DetailsPanel from "../features/downloads/DetailsPanel.svelte";
  import { ui } from "../stores/ui.svelte";

  let maximized = $state(false);
</script>

<div class="shell">
  <TitleBar bind:maximized />
  <Toolbar />
  <div class="content" class:with-details={ui.detailsVisible}>
    <Sidebar />
    <main class="main">
      <DownloadTable />
    </main>
    {#if ui.detailsVisible}
      <DetailsPanel />
    {/if}
  </div>
  <StatusBar />
</div>

<style>
  .shell {
    display: grid;
    grid-template-rows: var(--titlebar-h) var(--toolbar-h) minmax(0, 1fr) var(--statusbar-h);
    height: 100%;
    background: var(--bg);
  }

  .content {
    display: grid;
    grid-template-columns: var(--sidebar-w) minmax(0, 1fr);
    min-height: 0;
  }

  .content.with-details {
    grid-template-columns: var(--sidebar-w) minmax(0, 1fr) var(--details-w);
  }

  .main {
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--bg);
  }
</style>
