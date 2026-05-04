<script lang="ts">
  import { Button } from "$lib/components/ui/button";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
</script>

<div class="bg-background flex min-h-screen items-center justify-center px-6">
  <div class="flex w-full max-w-sm flex-col gap-10 text-center">
    <header class="flex flex-col gap-3">
      <h1 class="text-4xl leading-[1.05] font-semibold tracking-tight">Out of Book</h1>
      <p class="text-muted-foreground text-sm leading-relaxed">
        Drill chess openings.<br />
        Stay in book longer than the bot.
      </p>
    </header>

    <nav class="flex flex-col gap-2">
      <Button href="/daily" size="lg" class="group w-full gap-2">
        Today's Challenge
        <ArrowRight class="size-4 transition-transform group-hover:translate-x-1" />
      </Button>
      <Button href="/practice" size="lg" variant="outline" class="w-full">Practice</Button>
    </nav>
  </div>
</div>
