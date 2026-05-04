<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { resolve } from "$app/paths";
  import { page } from "$app/state";
  import { Button } from "$lib/components/ui/button";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import { dataset, checkDatasetStatus, startDownload } from "$lib/dataset/state.svelte";

  function returnPath(raw: string | null): "/" | "/practice" | "/daily" {
    if (raw === "/practice") return "/practice";
    if (raw === "/daily") return "/daily";
    return "/";
  }
  const fromUrl = $derived(returnPath(page.url.searchParams.get("from")));

  onMount(() => {
    void checkDatasetStatus();
  });

  $effect(() => {
    if (dataset.phase === "ready") {
      void goto(resolve(fromUrl), { replaceState: true });
    }
  });

  const phase = $derived(dataset.phase);
  const progress = $derived(dataset.progress);
  const stage = $derived(progress?.stage ?? "downloading");
  const percent = $derived(
    progress && progress.bytesTotal > 0
      ? ((progress.bytesDownloaded / progress.bytesTotal) * 100).toFixed(1)
      : "0.0",
  );
  const downloadedMb = $derived(
    progress ? (progress.bytesDownloaded / 1_048_576).toFixed(1) : "0.0",
  );
  const totalMb = $derived(
    progress && progress.bytesTotal > 0 ? (progress.bytesTotal / 1_048_576).toFixed(0) : "—",
  );
</script>

<div class="bg-background flex min-h-screen items-center justify-center px-6">
  <div class="flex w-full max-w-sm flex-col gap-8 text-center">
    {#if phase === "needs_download" || phase === "checking"}
      <span class="text-muted-foreground font-mono text-[11px] tracking-[0.2em] uppercase">
        One-time setup
      </span>

      <h1 class="text-3xl leading-[1.1] font-semibold tracking-tight text-balance">
        Download the opening database.
      </h1>

      <p class="text-muted-foreground font-mono text-xs tabular-nums">
        ~100 MB &nbsp;·&nbsp; saved in your browser
      </p>

      <Button
        onclick={() => startDownload()}
        size="lg"
        class="group w-full gap-2"
        disabled={phase === "checking"}
      >
        {phase === "checking" ? "Checking" : "Download"}
        {#if phase !== "checking"}
          <ArrowRight class="size-4 transition-transform group-hover:translate-x-1" />
        {/if}
      </Button>
    {:else if phase === "downloading"}
      <span class="text-muted-foreground font-mono text-[11px] tracking-[0.2em] uppercase">
        {stage === "downloading" ? "Downloading" : "Mounting"}
      </span>

      <div class="flex flex-col gap-1">
        <span
          class="font-mono text-5xl leading-none font-medium tracking-tight tabular-nums sm:text-6xl"
        >
          {percent}<span class="text-muted-foreground text-2xl">%</span>
        </span>
      </div>

      <div class="bg-muted h-[2px] w-full overflow-hidden">
        <div
          class="bg-primary h-full transition-[width] duration-150 ease-out"
          style="width: {percent}%"
        ></div>
      </div>

      <p class="text-muted-foreground font-mono text-[11px] tabular-nums">
        {downloadedMb} / {totalMb} MB
      </p>
    {:else if phase === "error"}
      <span class="text-destructive font-mono text-[11px] tracking-[0.2em] uppercase">
        Failed
      </span>

      <p class="text-foreground text-sm break-words">
        {dataset.errorMessage ?? "Unknown error"}
      </p>

      <Button onclick={() => startDownload()} size="lg" class="group w-full gap-2">
        Retry
        <ArrowRight class="size-4 transition-transform group-hover:translate-x-1" />
      </Button>
    {/if}
  </div>
</div>
