<script lang="ts">
  import { bootstrapGerenteAccount, loginUser } from './api';
  import { DEFAULT_ORDEXA_FALLBACK_ICON } from './brandingUtils';
  import { isValidUsernameFormat, sanitizeUsernameInput } from './username';
  import type { LoginResponse } from './types';

  interface Props {
    isDarkMode: boolean;
    needsSetup: boolean;
    bootstrapRoleName: string;
    cornerLogoUrl?: string;
    sessionNotice?: string | null;
    onAuthenticated: (resp: LoginResponse) => void;
  }

  let {
    isDarkMode,
    needsSetup,
    bootstrapRoleName,
    cornerLogoUrl = DEFAULT_ORDEXA_FALLBACK_ICON,
    sessionNotice = null,
    onAuthenticated,
  }: Props = $props();

  function handleLogoError(e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    if (!img.src.includes(DEFAULT_ORDEXA_FALLBACK_ICON)) {
      img.src = DEFAULT_ORDEXA_FALLBACK_ICON;
    }
  }

  // Modo Login
  let username = $state('');
  let password = $state('');
  let showPassword = $state(false);
  let rememberSession = $state(false);

  // Modo Primer Acceso (Gerente)
  let setupFullName = $state('');
  let setupUsername = $state('');
  let setupEmail = $state('');
  let setupPhone = $state('');
  let setupPassword = $state('');
  let setupPasswordConfirm = $state('');
  let showSetupPassword = $state(false);

  let submitting = $state(false);
  let errorMsg = $state<string | null>(null);

  function handleLoginUsernameInput(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const clean = sanitizeUsernameInput(input.value);
    username = clean;
    if (input.value !== clean) input.value = clean;
  }

  function handleSetupUsernameInput(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const clean = sanitizeUsernameInput(input.value);
    setupUsername = clean;
    if (input.value !== clean) input.value = clean;
  }

  async function handleLoginSubmit(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = null;
    const cleanUsername = sanitizeUsernameInput(username);
    username = cleanUsername;

    if (!cleanUsername || !password) {
      errorMsg = 'Ingresa tu usuario y contraseña para continuar.';
      return;
    }
    if (!isValidUsernameFormat(cleanUsername)) {
      errorMsg = 'El usuario debe tener entre 3 y 60 letras mayúsculas (A-Z), sin números ni signos.';
      return;
    }
    submitting = true;
    try {
      const resp = await loginUser({
        username: cleanUsername,
        password,
        remember_session: rememberSession,
      });
      onAuthenticated(resp);
    } catch (err: any) {
      errorMsg = err?.message || 'No se pudo iniciar sesión.';
    } finally {
      submitting = false;
    }
  }

  async function handleBootstrapSubmit(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = null;
    const cleanSetupUsername = sanitizeUsernameInput(setupUsername);
    setupUsername = cleanSetupUsername;

    if (setupFullName.trim().length < 2) {
      errorMsg = 'Ingresa tu nombre completo.';
      return;
    }
    if (!isValidUsernameFormat(cleanSetupUsername)) {
      errorMsg = 'El usuario debe tener entre 3 y 60 letras mayúsculas (A-Z), sin números ni signos.';
      return;
    }
    if (setupPassword.trim().length === 0) {
      errorMsg = 'La contraseña no puede consistir únicamente en espacios.';
      return;
    }
    if ([...setupPassword].length < 8) {
      errorMsg = 'La contraseña debe tener al menos 8 caracteres (puedes usar una frase segura).';
      return;
    }
    if (setupPassword !== setupPasswordConfirm) {
      errorMsg = 'Las contraseñas no coinciden.';
      return;
    }

    submitting = true;
    try {
      const resp = await bootstrapGerenteAccount({
        full_name: setupFullName.trim(),
        username: cleanSetupUsername,
        email: setupEmail.trim() || null,
        phone: setupPhone.trim() || null,
        password: setupPassword,
      });
      onAuthenticated(resp);
    } catch (err: any) {
      errorMsg = err?.message || 'No se pudo crear la cuenta inicial de Gerencia.';
    } finally {
      submitting = false;
    }
  }
</script>

<div
  class={`min-h-screen w-full flex items-center justify-center p-4 sm:p-6 relative overflow-hidden transition-colors duration-200 ${
    isDarkMode ? 'bg-[#050914] text-slate-100' : 'bg-[#eef3f9] text-slate-900'
  }`}
>
  <!-- Retícula sutil JANTRAR y resplandores ambientales estáticos -->
  <div
    class="pointer-events-none absolute inset-0"
    style={isDarkMode
      ? 'background-image: radial-gradient(rgba(56, 189, 248, 0.08) 1px, transparent 1px); background-size: 26px 26px;'
      : 'background-image: radial-gradient(rgba(0, 128, 255, 0.10) 1px, transparent 1px); background-size: 26px 26px;'}
    aria-hidden="true"
  ></div>
  <div
    class="pointer-events-none absolute -top-44 -left-40 w-[520px] h-[520px] rounded-full blur-3xl opacity-25"
    style="background: radial-gradient(circle, #0080FF 0%, transparent 70%);"
    aria-hidden="true"
  ></div>
  <div
    class="pointer-events-none absolute -bottom-44 -right-40 w-[480px] h-[480px] rounded-full blur-3xl opacity-20"
    style="background: radial-gradient(circle, #0ea5e9 0%, transparent 70%);"
    aria-hidden="true"
  ></div>

  <div
    class={`w-full ${needsSetup ? 'max-w-[960px]' : 'max-w-[900px]'} rounded-3xl border shadow-2xl relative z-10 overflow-hidden grid grid-cols-1 lg:grid-cols-12 ${
      isDarkMode
        ? 'bg-[#0c1324]/95 border-slate-800/90 shadow-black/70'
        : 'bg-white border-slate-200/90 shadow-slate-300/60'
    }`}
  >
    <!-- Panel Lateral Izquierdo: Identidad Corporativa JANTRAR / Cablenet -->
    <aside
      data-login-brand-panel="true"
      class="hidden lg:flex lg:col-span-5 flex-col justify-between p-8 xl:p-9 relative overflow-hidden text-white"
      style="background: linear-gradient(155deg, #031024 0%, #071e42 56%, #0058b8 100%);"
    >
      <!-- Acento decorativo superior -->
      <div
        class="pointer-events-none absolute -top-24 -right-24 w-64 h-64 rounded-full blur-2xl opacity-35"
        style="background: radial-gradient(circle, #38bdf8 0%, transparent 70%);"
        aria-hidden="true"
      ></div>
      <div
        class="pointer-events-none absolute inset-0 opacity-15"
        style="background-image: radial-gradient(rgba(255, 255, 255, 0.35) 1px, transparent 1px); background-size: 20px 20px;"
        aria-hidden="true"
      ></div>

      <div class="relative z-10 space-y-6">
        <!-- Marca ORDEXA / by JANTRAR -->
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-3">
            <div class="w-11 h-11 rounded-2xl bg-white/10 border border-white/15 backdrop-blur-sm flex items-center justify-center shadow-lg shadow-black/20 p-1.5">
              <img
                src={cornerLogoUrl}
                alt="ORDEXA"
                onerror={handleLogoError}
                class="w-full h-full object-contain rounded-lg"
              />
            </div>
            <div>
              <div class="font-extrabold text-xl tracking-tight leading-none flex items-center">
                <span class="text-white">ORD</span>
                <span data-brand-accent="true" class="text-sky-400">EXA</span>
              </div>
              <div
                data-brand-muted="true"
                class="text-[10px] font-bold uppercase tracking-[0.18em] mt-1 text-slate-200/80"
              >
                by JANTRAR
              </div>
            </div>
          </div>

          <span
            data-brand-pill="true"
            class="px-2.5 py-1 rounded-full text-[10px] font-bold tracking-wider uppercase bg-white/10 border border-white/15 text-sky-200"
          >
            MCT
          </span>
        </div>

        <div class="pt-2 space-y-3">
          <h1 class="text-2xl font-extrabold tracking-tight leading-snug text-white">
            Control de Programación de Órdenes de Trabajo
          </h1>
          <p data-brand-muted="true" class="text-xs leading-relaxed text-slate-200/85">
            Plataforma corporativa para coordinación operativa, despacho técnico y seguimiento en tiempo real.
          </p>
        </div>

        <!-- Pilares operativos limpios -->
        <div class="space-y-2.5 pt-2">
          <div class="flex items-start gap-3 p-3 rounded-2xl bg-white/[0.06] border border-white/10 backdrop-blur-xs">
            <div class="w-8 h-8 rounded-xl bg-[#0080FF]/25 border border-sky-400/30 flex items-center justify-center shrink-0 mt-0.5">
              <svg class="w-4 h-4 text-sky-300" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2" />
              </svg>
            </div>
            <div class="min-w-0">
              <div class="text-xs font-bold text-white">Centro de Control</div>
              <div data-brand-muted="true" class="text-[11px] leading-snug text-slate-200/80">
                Programación ágil, prioridades y control SLA.
              </div>
            </div>
          </div>

          <div class="flex items-start gap-3 p-3 rounded-2xl bg-white/[0.06] border border-white/10 backdrop-blur-xs">
            <div class="w-8 h-8 rounded-xl bg-[#0080FF]/25 border border-sky-400/30 flex items-center justify-center shrink-0 mt-0.5">
              <svg class="w-4 h-4 text-sky-300" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17.657 16.657L13.414 20.9a1.998 1.998 0 01-2.827 0l-4.244-4.243a8 8 0 1111.314 0z" />
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 11a3 3 0 11-6 0 3 3 0 016 0z" />
              </svg>
            </div>
            <div class="min-w-0">
              <div class="text-xs font-bold text-white">Cobertura y Técnicos</div>
              <div data-brand-muted="true" class="text-[11px] leading-snug text-slate-200/80">
                Visibilidad territorial por bases, sectores y rutas.
              </div>
            </div>
          </div>

          <div class="flex items-start gap-3 p-3 rounded-2xl bg-white/[0.06] border border-white/10 backdrop-blur-xs">
            <div class="w-8 h-8 rounded-xl bg-[#0080FF]/25 border border-sky-400/30 flex items-center justify-center shrink-0 mt-0.5">
              <svg class="w-4 h-4 text-sky-300" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z" />
              </svg>
            </div>
            <div class="min-w-0">
              <div class="text-xs font-bold text-white">Auditoría Operativa</div>
              <div data-brand-muted="true" class="text-[11px] leading-snug text-slate-200/80">
                Historial detallado de movimientos y bitácoras.
              </div>
            </div>
          </div>
        </div>
      </div>

      <div class="relative z-10 pt-6 mt-6 border-t border-white/10 flex items-center justify-between text-[11px]">
        <span data-brand-muted="true" class="font-medium text-slate-200/80">
          ORDEXA · by JANTRAR
        </span>
        <span data-brand-online="true" class="inline-flex items-center gap-1.5 font-semibold text-emerald-300">
          <span class="w-2 h-2 rounded-full bg-emerald-400 shadow-xs shadow-emerald-400/60"></span>
          En línea
        </span>
      </div>
    </aside>

    <!-- Panel Derecho: Formulario Moderno de Autenticación -->
    <div class="lg:col-span-7 flex flex-col justify-between p-5 sm:p-9 xl:p-10">
      <div>
        <!-- Encabezado compacto solo visible en pantallas pequeñas -->
        <div
          class={`lg:hidden flex items-center justify-between gap-3 pb-5 mb-6 border-b ${
            isDarkMode ? 'border-slate-800' : 'border-slate-200'
          }`}
        >
          <div class="flex items-center gap-3">
            <img src={cornerLogoUrl} alt="ORDEXA" onerror={handleLogoError} class="w-9 h-9 object-contain rounded-lg shrink-0" />
            <div>
              <div class="font-extrabold text-lg tracking-tight leading-none flex items-center">
                <span class={isDarkMode ? 'text-white' : 'text-[#031024]'}>ORD</span>
                <span class="text-[#0080FF]">EXA</span>
              </div>
              <p class={`text-[10px] font-bold uppercase tracking-wider mt-0.5 ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                by JANTRAR · Mesa de Control
              </p>
            </div>
          </div>
        </div>

        {#if errorMsg}
          <div
            class={`mb-5 px-3.5 py-2.5 rounded-xl border text-xs font-medium flex items-start gap-2.5 ${
              isDarkMode
                ? 'bg-rose-950/50 border-rose-500/40 text-rose-200'
                : 'bg-rose-50 border-rose-200 text-rose-800'
            }`}
          >
            <svg class="w-4 h-4 flex-shrink-0 mt-0.5 text-rose-500" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4m0 4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z" />
            </svg>
            <span>{errorMsg}</span>
          </div>
        {:else if sessionNotice}
          <div
            class={`mb-5 px-3.5 py-2.5 rounded-xl border text-xs font-medium flex items-start gap-2.5 ${
              isDarkMode
                ? 'bg-amber-950/40 border-amber-500/40 text-amber-200'
                : 'bg-amber-50 border-amber-200 text-amber-900'
            }`}
          >
            <svg class="w-4 h-4 flex-shrink-0 mt-0.5 text-amber-500" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z" />
            </svg>
            <span>{sessionNotice}</span>
          </div>
        {/if}

        {#if needsSetup}
          <div class="mb-5">
            <span
              class={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[10px] font-bold uppercase tracking-wider border mb-2.5 ${
                isDarkMode
                  ? 'bg-violet-500/15 text-violet-300 border-violet-500/30'
                  : 'bg-blue-50 text-[#0080FF] border-blue-200'
              }`}
            >
              Configuración Inicial · {bootstrapRoleName}
            </span>
            <h2 class={`text-2xl font-extrabold tracking-tight ${isDarkMode ? 'text-white' : 'text-[#031024]'}`}>
              Crear Cuenta Maestra
            </h2>
            <p class={`text-xs mt-1 leading-relaxed ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              Aún no hay usuarios registrados. Configura la cuenta principal de <strong>{bootstrapRoleName}</strong> para comenzar.
            </p>
          </div>

          <form onsubmit={handleBootstrapSubmit} class="space-y-3.5">
            <div>
              <label class={`block text-[11px] font-semibold mb-1.5 ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} for="setup-fullname">
                Nombre Completo *
              </label>
              <input
                id="setup-fullname"
                type="text"
                bind:value={setupFullName}
                placeholder="Escribe tu nombre completo"
                required
                class={`w-full px-3.5 py-2.5 rounded-xl border text-xs outline-none transition-all ${
                  isDarkMode
                    ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/15'
                    : 'bg-slate-50 border-slate-300 text-slate-900 focus:bg-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/12'
                }`}
              />
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <div class="flex items-center justify-between mb-1.5">
                  <label class={`block text-[11px] font-semibold ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} for="setup-username">
                    Usuario *
                  </label>
                  <span class={`text-[9px] font-bold uppercase tracking-wider ${isDarkMode ? 'text-sky-400' : 'text-[#0080FF]'}`}>
                    Solo A–Z
                  </span>
                </div>
                <input
                  id="setup-username"
                  type="text"
                  value={setupUsername}
                  oninput={handleSetupUsernameInput}
                  placeholder="Escribe tu usuario"
                  maxlength={60}
                  autocapitalize="characters"
                  spellcheck={false}
                  autocomplete="username"
                  required
                  class={`w-full px-3.5 py-2.5 rounded-xl border font-mono text-xs font-semibold uppercase tracking-wider placeholder:normal-case placeholder:font-sans placeholder:font-normal placeholder:tracking-normal outline-none transition-all ${
                    isDarkMode
                      ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/15'
                      : 'bg-slate-50 border-slate-300 text-slate-900 focus:bg-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/12'
                  }`}
                />
              </div>

              <div>
                <label class={`block text-[11px] font-semibold mb-1.5 ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} for="setup-phone">
                  Teléfono (opcional)
                </label>
                <input
                  id="setup-phone"
                  type="text"
                  bind:value={setupPhone}
                  placeholder="Ej. +504 ..."
                  class={`w-full px-3.5 py-2.5 rounded-xl border text-xs outline-none transition-all ${
                    isDarkMode
                      ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/15'
                      : 'bg-slate-50 border-slate-300 text-slate-900 focus:bg-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/12'
                  }`}
                />
              </div>
            </div>

            <div>
              <label class={`block text-[11px] font-semibold mb-1.5 ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} for="setup-email">
                Correo Corporativo (opcional)
              </label>
              <input
                id="setup-email"
                type="email"
                bind:value={setupEmail}
                placeholder="gerencia@jantrar.com"
                class={`w-full px-3.5 py-2.5 rounded-xl border text-xs outline-none transition-all ${
                  isDarkMode
                    ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/15'
                    : 'bg-slate-50 border-slate-300 text-slate-900 focus:bg-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/12'
                }`}
              />
            </div>

            <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label class={`block text-[11px] font-semibold mb-1.5 ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} for="setup-password">
                  Contraseña (mín. 8) *
                </label>
                <div class="relative">
                  <input
                    id="setup-password"
                    type={showSetupPassword ? 'text' : 'password'}
                    bind:value={setupPassword}
                    autocomplete="new-password"
                    required
                    class={`w-full px-3.5 py-2.5 pr-12 rounded-xl border text-xs outline-none transition-all ${
                      isDarkMode
                        ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/15'
                        : 'bg-slate-50 border-slate-300 text-slate-900 focus:bg-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/12'
                    }`}
                  />
                  <button
                    type="button"
                    onclick={() => (showSetupPassword = !showSetupPassword)}
                    class="absolute right-1.5 top-1/2 -translate-y-1/2 px-2 py-1.5 rounded text-slate-400 hover:text-[#0080FF] text-[10px] font-semibold cursor-pointer"
                    tabindex="-1"
                  >
                    {showSetupPassword ? 'Ocultar' : 'Ver'}
                  </button>
                </div>
              </div>

              <div>
                <label class={`block text-[11px] font-semibold mb-1.5 ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} for="setup-password-confirm">
                  Confirmar Contraseña *
                </label>
                <input
                  id="setup-password-confirm"
                  type={showSetupPassword ? 'text' : 'password'}
                  bind:value={setupPasswordConfirm}
                  autocomplete="new-password"
                  required
                  class={`w-full px-3.5 py-2.5 rounded-xl border text-xs outline-none transition-all ${
                    isDarkMode
                      ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/15'
                      : 'bg-slate-50 border-slate-300 text-slate-900 focus:bg-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/12'
                  }`}
                />
              </div>
            </div>

            <div>
              <label
                for="login-remember-session"
                class={`flex items-start gap-2.5 p-2.5 rounded-xl border cursor-pointer select-none transition-colors ${
                  rememberSession
                    ? isDarkMode
                      ? 'bg-[#0080FF]/10 border-[#0080FF]/45'
                      : 'bg-blue-50/80 border-blue-300'
                    : isDarkMode
                      ? 'bg-[#060a14]/60 border-slate-800 hover:border-slate-700'
                      : 'bg-slate-50/70 border-slate-200 hover:border-slate-300'
                }`}
              >
                <input
                  id="login-remember-session"
                  type="checkbox"
                  bind:checked={rememberSession}
                  class="mt-0.5 w-4 h-4 rounded border-slate-400 text-[#0080FF] focus:ring-[#0080FF] cursor-pointer shrink-0"
                />
                <div class="min-w-0">
                  <div class={`text-xs font-semibold ${isDarkMode ? 'text-slate-100' : 'text-slate-800'}`}>
                    Mantener sesión iniciada (12 horas)
                  </div>
                  <p class={`text-[11px] leading-snug mt-0.5 ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    Solo en equipo personal. Sin marcar, se cierra al cerrar el navegador o tras 30 min sin actividad.
                  </p>
                </div>
              </label>
            </div>

            <button
              type="submit"
              data-login-submit="true"
              disabled={submitting}
              class="w-full py-3 px-5 rounded-xl bg-gradient-to-r from-[#0080FF] to-[#0066D6] hover:from-[#0073E6] hover:to-[#0057BA] disabled:opacity-60 text-white font-bold text-xs shadow-lg shadow-[#0080FF]/25 transition-all cursor-pointer mt-2"
            >
              {submitting ? 'Configurando cuenta de Gerencia...' : 'Crear Cuenta de Gerente e Ingresar'}
            </button>
          </form>
        {:else}
          <!-- Encabezado moderno del formulario de acceso -->
          <div class="mb-7">
            <div class="inline-flex items-center gap-2 px-3 py-1 rounded-full text-[10px] font-bold uppercase tracking-widest border mb-3 {isDarkMode ? 'bg-[#0080FF]/15 text-sky-300 border-[#0080FF]/30' : 'bg-blue-50 text-[#0080FF] border-blue-200/80'}">
              <span class="w-1.5 h-1.5 rounded-full bg-[#0080FF]"></span>
              Portal Operativo ORDEXA
            </div>
            <h2 class={`text-2xl font-extrabold tracking-tight ${isDarkMode ? 'text-white' : 'text-[#031024]'}`}>
              Iniciar Sesión
            </h2>
            <p class={`text-xs mt-1.5 ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              Ingresa tus credenciales corporativas para continuar.
            </p>
          </div>

          <form onsubmit={handleLoginSubmit} class="space-y-5">
            <div>
              <div class="flex items-center justify-between mb-1.5">
                <label class={`block text-[11px] font-semibold ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} for="login-username">
                  Usuario
                </label>
                <span class={`text-[10px] font-semibold uppercase tracking-wider ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Mayúsculas A–Z
                </span>
              </div>
              <div class="relative">
                <span class={`pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 ${isDarkMode ? 'text-slate-500' : 'text-slate-400'}`}>
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z" />
                  </svg>
                </span>
                <input
                  id="login-username"
                  type="text"
                  value={username}
                  oninput={handleLoginUsernameInput}
                  placeholder="Escribe tu usuario"
                  maxlength={60}
                  autocapitalize="characters"
                  spellcheck={false}
                  autocomplete="username"
                  required
                  class={`w-full pl-10 pr-4 py-3 rounded-xl border font-mono text-xs font-semibold uppercase tracking-wider placeholder:normal-case placeholder:font-sans placeholder:font-normal placeholder:tracking-normal outline-none transition-all ${
                    isDarkMode
                      ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500 focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/15'
                      : 'bg-slate-50/90 border-slate-300 text-slate-900 placeholder-slate-400 focus:bg-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/12'
                  }`}
                />
              </div>
            </div>

            <div>
              <label class={`block text-[11px] font-semibold mb-1.5 ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`} for="login-password">
                Contraseña
              </label>
              <div class="relative">
                <span class={`pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 ${isDarkMode ? 'text-slate-500' : 'text-slate-400'}`}>
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 15v2m-6 4h12a2 2 0 002-2v-6a2 2 0 00-2-2H6a2 2 0 00-2 2v6a2 2 0 002 2zm10-10V7a4 4 0 00-8 0v4h8z" />
                  </svg>
                </span>
                <input
                  id="login-password"
                  type={showPassword ? 'text' : 'password'}
                  bind:value={password}
                  placeholder="••••••••"
                  autocomplete="current-password"
                  required
                  class={`w-full pl-10 pr-12 py-3 rounded-xl border text-xs outline-none transition-all ${
                    isDarkMode
                      ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500 focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/15'
                      : 'bg-slate-50/90 border-slate-300 text-slate-900 placeholder-slate-400 focus:bg-white focus:border-[#0080FF] focus:ring-4 focus:ring-[#0080FF]/12'
                  }`}
                />
                <button
                  type="button"
                  onclick={() => (showPassword = !showPassword)}
                  aria-label={showPassword ? 'Ocultar contraseña' : 'Mostrar contraseña'}
                  title={showPassword ? 'Ocultar contraseña' : 'Mostrar contraseña'}
                  class={`absolute right-3 top-1/2 -translate-y-1/2 p-1.5 rounded-lg transition-colors cursor-pointer ${
                    isDarkMode ? 'text-slate-400 hover:text-white hover:bg-slate-800/70' : 'text-slate-500 hover:text-slate-900 hover:bg-slate-200/60'
                  }`}
                  tabindex="-1"
                >
                  {#if showPassword}
                    <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13.875 18.825A10.05 10.05 0 0112 19c-4.478 0-8.268-2.943-9.543-7a9.97 9.97 0 011.563-3.029m5.858.908a3 3 0 114.243 4.243M9.878 9.878l4.242 4.242M9.88 9.88l-3.29-3.29m7.532 7.532l3.29 3.29M3 3l3.59 3.59m0 0A9.953 9.953 0 0112 5c4.478 0 8.268 2.943 9.543 7a10.025 10.025 0 01-4.132 5.411m0 0L21 21" />
                    </svg>
                  {:else}
                    <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" />
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M2.458 12C3.732 7.943 7.523 5 12 5c4.478 0 8.268 2.943 9.542 7-1.274 4.057-5.064 7-9.542 7-4.477 0-8.268-2.943-9.542-7z" />
                    </svg>
                  {/if}
                </button>
              </div>
            </div>

            <div>
              <label
                for="login-remember-session"
                class={`flex items-start gap-2.5 p-2.5 rounded-xl border cursor-pointer select-none transition-colors ${
                  rememberSession
                    ? isDarkMode
                      ? 'bg-[#0080FF]/10 border-[#0080FF]/45'
                      : 'bg-blue-50/80 border-blue-300'
                    : isDarkMode
                      ? 'bg-[#060a14]/60 border-slate-800 hover:border-slate-700'
                      : 'bg-slate-50/70 border-slate-200 hover:border-slate-300'
                }`}
              >
                <input
                  id="login-remember-session"
                  type="checkbox"
                  bind:checked={rememberSession}
                  class="mt-0.5 w-4 h-4 rounded border-slate-400 text-[#0080FF] focus:ring-[#0080FF] cursor-pointer shrink-0"
                />
                <div class="min-w-0">
                  <div class={`text-xs font-semibold ${isDarkMode ? 'text-slate-100' : 'text-slate-800'}`}>
                    Mantener sesión iniciada (12 horas)
                  </div>
                  <p class={`text-[11px] leading-snug mt-0.5 ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    Solo en equipo personal. Sin marcar, se cierra al cerrar el navegador o tras 30 min sin actividad.
                  </p>
                </div>
              </label>
            </div>

            <button
              type="submit"
              data-login-submit="true"
              disabled={submitting}
              class="w-full py-3 px-5 rounded-xl bg-gradient-to-r from-[#0080FF] to-[#0066D6] hover:from-[#0073E6] hover:to-[#0057BA] disabled:opacity-60 text-white font-bold text-xs shadow-lg shadow-[#0080FF]/25 active:scale-[0.99] transition-all cursor-pointer flex items-center justify-center gap-2"
            >
              {#if submitting}
                <span class="w-3.5 h-3.5 rounded-full border-2 border-white/40 border-t-white animate-spin"></span>
                <span>Verificando credenciales...</span>
              {:else}
                <span>Ingresar al Sistema</span>
                <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.2" d="M13 7l5 5m0 0l-5 5m5-5H6" />
                </svg>
              {/if}
            </button>
          </form>
        {/if}
      </div>

      <div
        class={`pt-6 mt-7 border-t flex flex-wrap items-center justify-between gap-2 text-[11px] ${
          isDarkMode ? 'border-slate-800/80 text-slate-500' : 'border-slate-100 text-slate-400'
        }`}
      >
        <span class="font-medium">ORDEXA · Control Operativo OT</span>
        <span class="font-mono text-[10px] tracking-wider uppercase">by JANTRAR</span>
      </div>
    </div>
  </div>
</div>
