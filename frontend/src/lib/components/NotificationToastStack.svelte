<script lang="ts">
  import { appSession } from '../state/appSession.svelte';
</script>

<div
  class="fixed top-5 right-5 z-[9999] flex flex-col gap-2.5 max-w-sm w-full pointer-events-none"
  aria-live="assertive"
>
  {#each appSession.notifications as notif (notif.id)}
    <div
      class="pointer-events-auto rounded-xl p-3.5 shadow-2xl border backdrop-blur-md transition-all duration-300
        {notif.type === 'error' ? (appSession.isDarkMode ? 'bg-[#150a0e]/95 border-rose-500/50 text-rose-200 shadow-rose-950/40' : 'bg-white border-rose-300 text-rose-800 shadow-rose-200/60') : ''}
        {notif.type === 'success' ? (appSession.isDarkMode ? 'bg-[#091510]/95 border-emerald-500/50 text-emerald-200 shadow-emerald-950/40' : 'bg-white border-emerald-300 text-emerald-800 shadow-emerald-200/60') : ''}
        {notif.type === 'warning' ? (appSession.isDarkMode ? 'bg-[#181308]/95 border-amber-500/50 text-amber-200 shadow-amber-950/40' : 'bg-white border-amber-300 text-amber-800 shadow-amber-200/60') : ''}
        {notif.type === 'info' ? (appSession.isDarkMode ? 'bg-[#0a1222]/95 border-sky-500/50 text-sky-200 shadow-sky-950/40' : 'bg-white border-sky-300 text-sky-800 shadow-sky-200/60') : ''}"
      role="alert"
    >
      <div class="flex items-start gap-3">
        {#if notif.type === 'error'}
          <div class="w-7 h-7 rounded-lg bg-rose-500/20 border border-rose-500/40 flex items-center justify-center flex-shrink-0 text-rose-400 mt-0.5">
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
          </div>
        {:else if notif.type === 'success'}
          <div class="w-7 h-7 rounded-lg bg-emerald-500/20 border border-emerald-500/40 flex items-center justify-center flex-shrink-0 text-emerald-400 mt-0.5">
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
          </div>
        {:else if notif.type === 'warning'}
          <div class="w-7 h-7 rounded-lg bg-amber-500/20 border border-amber-500/40 flex items-center justify-center flex-shrink-0 text-amber-400 mt-0.5">
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
          </div>
        {:else}
          <div class="w-7 h-7 rounded-lg bg-sky-500/20 border border-sky-500/40 flex items-center justify-center flex-shrink-0 text-sky-400 mt-0.5">
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
          </div>
        {/if}

        <div class="flex-1 min-w-0">
          {#if notif.title}
            <div class="text-[11px] font-bold uppercase tracking-wider mb-0.5
              {notif.type === 'error' ? 'text-rose-400' : ''}
              {notif.type === 'success' ? 'text-emerald-400' : ''}
              {notif.type === 'warning' ? 'text-amber-400' : ''}
              {notif.type === 'info' ? 'text-sky-400' : ''}">
              {notif.title}
            </div>
          {/if}
          <div class="text-xs leading-snug break-words {appSession.isDarkMode ? 'text-slate-200' : 'text-slate-700'}">
            {notif.message}
          </div>
        </div>

        <button
          type="button"
          onclick={() => appSession.dismissNotification(notif.id)}
          class="text-slate-400 hover:text-white p-1 rounded-md hover:bg-slate-800/60 transition"
          aria-label="Cerrar notificación"
        >
          <svg class="w-3.5 h-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12"/></svg>
        </button>
      </div>
    </div>
  {/each}
</div>
