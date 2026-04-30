<script lang="ts">
  import { Button } from "$lib/components/ui/button";
  import { findOpening } from "$lib/data/openings";
  import type { DailyResult } from "$lib/game/persistence";

  type Props = { result: DailyResult };
  let { result }: Props = $props();

  const opening = $derived(findOpening(result.openingId));
  const solved = $derived(result.terminal === "oob");

  let copied = $state(false);

  function buildShareText(): string {
    const movesLabel = result.score === 1 ? "move" : "moves";
    const status = solved
      ? `Solved · ${result.score} ${movesLabel}`
      : `Failed · ${result.score} ${movesLabel}`;
    const url = typeof window !== "undefined" ? `${window.location.origin}/daily` : "";
    const lines = [
      "Out of Book",
      `Daily ${result.date}`,
      `${opening?.name ?? result.openingId} (${result.difficulty})`,
      status,
      url,
    ];
    return lines.filter(Boolean).join("\n");
  }

  async function share(): Promise<void> {
    const text = buildShareText();
    if (typeof navigator === "undefined" || !navigator.clipboard) return;
    await navigator.clipboard.writeText(text);
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }
</script>

<div class="mx-auto flex w-full max-w-md flex-col gap-8 p-6 pt-16">
  <header class="flex flex-col gap-2">
    <h1 class="text-3xl leading-tight font-semibold tracking-tight">Daily Challenge</h1>
    <p class="text-muted-foreground text-sm">{result.date}</p>
  </header>

  <section class="flex flex-col gap-3">
    <div class="text-xs tracking-wide uppercase {solved ? 'text-foreground' : 'text-destructive'}">
      {solved ? "Solved" : "Failed"}
    </div>
    <div class="text-4xl leading-tight font-semibold tracking-tight">
      {result.score}
    </div>
    <div class="text-muted-foreground text-sm">
      {opening?.name ?? result.openingId} · {result.difficulty}
    </div>
  </section>

  <div class="flex flex-col gap-3">
    <Button onclick={share} size="lg" class="w-full">
      {copied ? "Copied" : "Share"}
    </Button>
    <p class="text-muted-foreground text-center text-xs">Come back tomorrow.</p>
  </div>
</div>
