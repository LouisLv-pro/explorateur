// Lecteur audio et vidéo (docs/specs/apercu-media.md) : fonctions pures, sans React ni DOM.

/** Saut des flèches `←` et `→`, en secondes. */
export const SEEK_STEP = 5;

/** Vitesses de lecture proposées (le libellé s'affiche avec `speedLabel`). */
export const SPEEDS: readonly number[] = [0.5, 1, 1.25, 1.5, 2];

/** `0:42`, `3:15`, `1:02:05` (heures seulement au-delà d'une heure). Valeur absente : `0:00`. */
export function formatTime(seconds: number): string {
  // Tolérance de 10 ms : après un saut à mi-durée, le lecteur se cale à 0,99997 s et afficherait
  // `0:00` au lieu de `0:01`.
  const total = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds + 0.01) : 0;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  if (h === 0) return `${m}:${ss}`;
  return `${h}:${String(m).padStart(2, "0")}:${ss}`;
}

/** Position après un saut de `delta` secondes, bornée à `0` et à la durée (si elle est connue). */
export function seekTarget(current: number, delta: number, duration: number): number {
  const target = current + delta;
  const max = Number.isFinite(duration) && duration > 0 ? duration : Infinity;
  return Math.min(Math.max(target, 0), max);
}

/** Position (en secondes) d'un clic à `x` sur une barre qui va de `left` sur `width` pixels. */
export function timeAt(x: number, left: number, width: number, duration: number): number {
  if (width <= 0 || !Number.isFinite(duration)) return 0;
  const ratio = Math.min(Math.max((x - left) / width, 0), 1);
  return ratio * duration;
}

/** Libellé d'une vitesse : `1×`, `1,25×` en français, `1.25×` en anglais. */
export function speedLabel(speed: number, language: string): string {
  return `${new Intl.NumberFormat(language).format(speed)}×`;
}

/** Fin de la partie déjà chargée (en secondes) à la position `current`, `0` si rien. */
export function bufferedEnd(buffered: TimeRanges, current: number): number {
  for (let i = 0; i < buffered.length; i++) {
    if (buffered.start(i) <= current + 0.1 && current <= buffered.end(i)) return buffered.end(i);
  }
  return 0;
}
