<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    message: string;
    hint?: string;
    isDarkMode?: boolean;
    variant?: 'dashed-box' | 'plain';
    paddingClass?: string;
    messageClass?: string;
    children?: Snippet;
  }

  let {
    message,
    hint,
    isDarkMode = true,
    variant = 'dashed-box',
    paddingClass = 'p-6',
    messageClass = 'font-medium text-xs',
    children,
  }: Props = $props();
</script>

{#if variant === 'dashed-box'}
  <div
    class={`${paddingClass} text-center rounded-xl border border-dashed ${
      isDarkMode ? 'border-slate-800 text-slate-500' : 'border-slate-300 text-slate-400'
    }`}
  >
    <p class={messageClass}>{message}</p>
    {#if hint}
      <p class="text-[11px] opacity-80 mt-1">{hint}</p>
    {/if}
    {#if children}
      <div class="mt-2.5 flex justify-center">
        {@render children()}
      </div>
    {/if}
  </div>
{:else}
  <div class={`${paddingClass} text-center text-xs text-slate-400 space-y-1`}>
    <div class={messageClass}>{message}</div>
    {#if hint}
      <div class="text-[11px] opacity-80">{hint}</div>
    {/if}
    {#if children}
      <div class="pt-2 flex justify-center">
        {@render children()}
      </div>
    {/if}
  </div>
{/if}
