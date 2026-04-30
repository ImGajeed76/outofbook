<script lang="ts">
  import { Button } from "$lib/components/ui/button";
</script>

<div class="flex flex-col">
  <main class="flex flex-col items-center px-6 pt-20 pb-16">
    <div class="flex w-full max-w-sm flex-col items-center gap-10 text-center">
      <header class="flex flex-col gap-3">
        <h1 class="text-5xl leading-[1.05] font-semibold tracking-tight">Out of Book</h1>
        <p class="text-muted-foreground text-xs/relaxed">
          Drill chess opening theory.<br />
          One mistake ends the run.
        </p>
      </header>

      <nav class="flex w-full flex-col gap-2">
        <Button href="/daily" size="lg" class="w-full">Daily Challenge</Button>
        <Button href="/practice" size="lg" variant="outline" class="w-full">Practice</Button>
      </nav>

      <ol class="flex w-full flex-col gap-3 text-left text-xs/relaxed">
        <li class="flex gap-4">
          <span class="text-muted-foreground tabular-nums">01</span>
          <span>Pick an opening to drill.</span>
        </li>
        <li class="flex gap-4">
          <span class="text-muted-foreground tabular-nums">02</span>
          <span>Play the canonical theory move at every ply.</span>
        </li>
        <li class="flex gap-4">
          <span class="text-muted-foreground tabular-nums">03</span>
          <span>Survive until the bot runs out of book.</span>
        </li>
      </ol>
    </div>
  </main>

  <footer class="border-border border-t px-6 py-5 text-center">
    <p class="text-muted-foreground text-xs/relaxed">
      No accounts, no backend. Built on Lichess opening data.
    </p>
  </footer>
</div>
