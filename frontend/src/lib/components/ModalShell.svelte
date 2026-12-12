<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    zIndexClass?: string;
    variant?: 'center' | 'drawer';
    backdropClass?: string;
    panelClass?: string;
    panelStyle?: string;
    ariaLabelledby?: string;
    onClose?: () => void;
    closeOnEscape?: boolean;
    closeOnBackdrop?: boolean;
    children: Snippet;
  }

  let {
    zIndexClass = 'z-50',
    variant = 'center',
    backdropClass,
    panelClass = '',
    panelStyle,
    ariaLabelledby,
    onClose,
    closeOnEscape = false,
    closeOnBackdrop = false,
    children,
  }: Props = $props();

  let resolvedBackdropClass = $derived(
    backdropClass ??
      (variant === 'drawer'
        ? `fixed inset-0 ${zIndexClass} flex justify-end bg-black/55 backdrop-blur-xs transition-opacity animate-fadeIn`
        : `fixed inset-0 ${zIndexClass} flex items-center justify-center p-4 bg-black/80 backdrop-blur-sm animate-in fade-in duration-150`)
  );

  function handleWindowKeydown(e: KeyboardEvent) {
    if (closeOnEscape && onClose && e.key === 'Escape') {
      onClose();
    }
  }

  function handleBackdropClick(e: MouseEvent) {
    if (closeOnBackdrop && onClose && e.target === e.currentTarget) {
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class={resolvedBackdropClass}
  role="dialog"
  aria-modal="true"
  aria-labelledby={ariaLabelledby}
  tabindex="-1"
  onkeydown={handleWindowKeydown}
  onclick={closeOnBackdrop ? handleBackdropClick : undefined}
>
  {#if panelClass || panelStyle}
    <div class={panelClass} style={panelStyle}>
      {@render children()}
    </div>
  {:else}
    {@render children()}
  {/if}
</div>
