<script lang="ts">
  import { appSession } from '../state/appSession.svelte';
</script>

{#if appSession.isChangePasswordModalOpen && appSession.currentUser}
  <div class="fixed inset-0 z-[9997] flex items-center justify-center p-4 bg-black/70 backdrop-blur-xs">
    <div
      class={`w-full max-w-md rounded-2xl border shadow-2xl overflow-hidden ${
        appSession.isDarkMode
          ? 'bg-[#0c1324] border-slate-700 text-slate-100'
          : 'bg-white border-slate-200 text-slate-900'
      }`}
    >
      <div
        class={`px-5 py-3.5 border-b flex items-center justify-between ${
          appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'
        }`}
      >
        <h3 class="text-sm font-bold">Cambiar Mi Contraseña (@{appSession.currentUser.username})</h3>
        <button
          type="button"
          onclick={() => (appSession.isChangePasswordModalOpen = false)}
          class="text-slate-400 hover:text-white text-sm font-bold cursor-pointer"
        >
          ✕
        </button>
      </div>

      <form onsubmit={appSession.handleSubmitChangePassword} class="p-5 space-y-3.5 text-xs">
        {#if appSession.cpError}
          <div class="px-3 py-2 rounded-lg bg-rose-500/15 border border-rose-500/40 text-rose-400 font-medium">
            {appSession.cpError}
          </div>
        {/if}

        <div>
          <label class="block text-[11px] font-semibold mb-1" for="cp-cur">Contraseña Actual *</label>
          <input
            id="cp-cur"
            type="password"
            bind:value={appSession.cpCurrentPassword}
            required
            class={`w-full px-3 py-2 rounded-lg border outline-none ${
              appSession.isDarkMode
                ? 'bg-[#060a14] border-slate-700 text-white'
                : 'bg-slate-50 border-slate-300'
            }`}
          />
        </div>

        <div>
          <label class="block text-[11px] font-semibold mb-1" for="cp-new">
            Nueva Contraseña (mín. 8) *
          </label>
          <input
            id="cp-new"
            type="password"
            bind:value={appSession.cpNewPassword}
            required
            class={`w-full px-3 py-2 rounded-lg border outline-none ${
              appSession.isDarkMode
                ? 'bg-[#060a14] border-slate-700 text-white'
                : 'bg-slate-50 border-slate-300'
            }`}
          />
        </div>

        <div>
          <label class="block text-[11px] font-semibold mb-1" for="cp-conf">
            Confirmar Nueva Contraseña *
          </label>
          <input
            id="cp-conf"
            type="password"
            bind:value={appSession.cpConfirmPassword}
            required
            class={`w-full px-3 py-2 rounded-lg border outline-none ${
              appSession.isDarkMode
                ? 'bg-[#060a14] border-slate-700 text-white'
                : 'bg-slate-50 border-slate-300'
            }`}
          />
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <button
            type="button"
            onclick={() => (appSession.isChangePasswordModalOpen = false)}
            class={`px-4 py-2 rounded-lg font-semibold border cursor-pointer ${
              appSession.isDarkMode
                ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
                : 'border-slate-300 text-slate-700 hover:bg-slate-100'
            }`}
          >
            Cancelar
          </button>
          <button
            type="submit"
            disabled={appSession.cpSubmitting}
            class="px-4 py-2 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-60 text-white font-bold cursor-pointer"
          >
            {appSession.cpSubmitting ? 'Guardando...' : 'Actualizar Contraseña'}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}
