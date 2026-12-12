/**
 * Normaliza un nombre de usuario permitiendo exclusivamente letras ASCII mayúsculas (A-Z).
 * Elimina acentos/diacríticos, números, espacios y cualquier signo.
 */
export function sanitizeUsernameInput(raw: string): string {
  return raw
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toUpperCase()
    .replace(/[^A-Z]/g, '')
    .slice(0, 60);
}

/**
 * Verifica que un nombre de usuario cumpla con 3 a 60 letras mayúsculas (A-Z) sin números ni signos.
 */
export function isValidUsernameFormat(raw: string): boolean {
  return /^[A-Z]{3,60}$/.test(raw);
}
