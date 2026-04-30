<script lang="ts">
  import { onMount } from "svelte";
  import { Button } from "$lib/components/ui/button";
  import { clearToken, getToken, setToken } from "$lib/api/auth";

  let tokenInput = $state("");
  let hasStored = $state(false);
  let saved = $state(false);

  onMount(() => {
    hasStored = getToken() !== null;
  });

  function save(): void {
    const value = tokenInput.trim();
    if (!value) return;
    setToken(value);
    hasStored = true;
    saved = true;
    tokenInput = "";
    setTimeout(() => (saved = false), 1500);
  }

  function clear(): void {
    clearToken();
    hasStored = false;
    saved = false;
  }
</script>

<div class="mx-auto flex w-full max-w-md flex-col gap-8 p-6 pt-16">
  <header class="flex flex-col gap-2">
    <h1 class="text-3xl leading-tight font-semibold tracking-tight">Settings</h1>
    <p class="text-muted-foreground text-xs/relaxed">
      Lichess requires a personal API token for the opening explorer and cloud-eval. The token is
      stored in your browser only.
    </p>
  </header>

  <section class="flex flex-col gap-4">
    <div class="flex flex-col gap-2">
      <label for="token" class="text-sm font-medium">Lichess API token</label>
      <input
        id="token"
        type="password"
        bind:value={tokenInput}
        placeholder={hasStored ? "Token already saved. Paste a new one to replace." : "lip_..."}
        autocomplete="off"
        spellcheck="false"
        class="border-input bg-background focus-visible:border-ring focus-visible:ring-ring/50 h-9 w-full rounded-none border px-3 text-xs transition-colors focus-visible:ring-1 focus-visible:outline-none"
      />
      <p class="text-muted-foreground text-xs/relaxed">
        Generate one at
        <a
          href="https://lichess.org/account/oauth/token/create?description=Out+of+Book"
          target="_blank"
          rel="noopener noreferrer"
          class="underline">lichess.org/account/oauth/token</a
        >. No scopes needed.
      </p>
    </div>

    <div class="flex items-center gap-2">
      <Button onclick={save} disabled={tokenInput.trim().length === 0}>
        {saved ? "Saved" : "Save"}
      </Button>
      {#if hasStored}
        <Button onclick={clear} variant="outline">Clear</Button>
      {/if}
    </div>

    <div class="text-muted-foreground text-xs">
      Status:
      {#if hasStored}
        <span class="text-foreground">Token saved.</span>
      {:else}
        <span class="text-destructive">No token. Practice and Daily will fail.</span>
      {/if}
    </div>
  </section>

  <footer class="flex justify-start">
    <Button href="/" variant="ghost" size="sm">Back</Button>
  </footer>
</div>
