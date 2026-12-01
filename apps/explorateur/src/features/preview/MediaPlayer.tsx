import {
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type PointerEvent,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { Maximize, Minimize, Music, Pause, Play, Volume1, Volume2, VolumeX } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { mediaAction, shortcutHint } from "@/features/shortcuts/shortcuts";
import { isField, OVERLAY } from "@/features/shortcuts/useShortcuts";
import { cn } from "@/lib/utils";
import { Message } from "./Message";
import {
  bufferedEnd,
  formatTime,
  SEEK_STEP,
  seekTarget,
  speedLabel,
  SPEEDS,
  timeAt,
} from "./media";

/** Ce que les métadonnées donnent pour l'en-tête : durée et, pour une vidéo, dimensions. */
export type MediaInfo = { duration: number; width: number; height: number };

/** Position (en secondes) qui force le décodage de la première image d'une vidéo. */
const FIRST_FRAME_TIME = 0.001;

// Volume et muet : gardés d'un média à l'autre pendant la session, pas entre deux lancements.
const session = { volume: 1, muted: false };

/** Bouton icône de la barre : 32 px, 44 px sous pointeur grossier. */
function BarButton({
  label,
  onClick,
  children,
}: {
  label: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon"
          aria-label={label}
          onClick={onClick}
          className="shrink-0 text-ink pointer-coarse:size-11"
        >
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent side="top">{label}</TooltipContent>
    </Tooltip>
  );
}

/**
 * Lecteur audio ou vidéo (spec apercu-media.md) sur l'URL `asset` du fichier, avec une barre de
 * contrôles maison, toujours visible. À monter avec `key` = chemin et version du fichier : l'état
 * (erreur, vitesse) est propre à chaque lecture. Le fichier s'ouvre en pause, seules les
 * métadonnées sont lues (`preload="metadata"`). Quand le lecteur est démonté ou masqué (autre
 * fichier, autre onglet), la lecture s'arrête et le fichier est libéré.
 */
export function MediaPlayer({
  kind,
  src,
  name,
  onInfo,
  onOpenDefault,
}: {
  kind: "video" | "audio";
  src: string;
  name: string;
  onInfo: (info: MediaInfo) => void;
  onOpenDefault: () => void;
}) {
  const { t, i18n } = useTranslation("preview");
  const mediaRef = useRef<HTMLMediaElement | null>(null);
  const setMedia = useCallback((el: HTMLMediaElement | null) => {
    mediaRef.current = el;
  }, []);
  const playerRef = useRef<HTMLDivElement>(null);

  const [failed, setFailed] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [current, setCurrent] = useState(0);
  const [duration, setDuration] = useState(0);
  const [loaded, setLoaded] = useState(0);
  const [drag, setDrag] = useState<number | null>(null);
  const [volume, setVolume] = useState(session.volume);
  const [muted, setMuted] = useState(session.muted);
  const [rate, setRate] = useState(1);
  const [fullscreen, setFullscreen] = useState(false);

  // Attache le fichier, le libère au démontage ou quand l'onglet est masqué (`<Activity>`).
  useEffect(() => {
    const el = mediaRef.current;
    const player = playerRef.current;
    if (el === null) return;
    el.src = src;
    return () => {
      if (document.fullscreenElement === player) void document.exitFullscreen();
      el.pause();
      el.removeAttribute("src");
      el.load();
    };
  }, [src, failed]);
  // Après `load()`, la vitesse, le volume et le muet reviennent aux défauts : ils sont reposés.
  useEffect(() => {
    const el = mediaRef.current;
    if (el !== null) el.playbackRate = rate;
  }, [rate, failed]);
  useEffect(() => {
    const el = mediaRef.current;
    if (el === null) return;
    el.volume = volume;
    el.muted = muted;
    session.volume = volume;
    session.muted = muted;
  }, [volume, muted, failed]);
  useEffect(() => {
    const player = playerRef.current;
    const onChange = () => setFullscreen(document.fullscreenElement === player);
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, [failed]);

  const toggle = useCallback(() => {
    const el = mediaRef.current;
    if (el === null) return;
    if (el.paused) el.play().catch(() => {});
    else el.pause();
  }, []);
  const seek = useCallback((time: number) => {
    const el = mediaRef.current;
    if (el === null) return;
    el.currentTime = time;
    setCurrent(time);
  }, []);

  // Espace, ← et → (spec apercu-media.md) : un seul lecteur écoute, celui de l'onglet visible.
  const onKeyDown = useEffectEvent((event: KeyboardEvent) => {
    const el = mediaRef.current;
    if (el === null || event.defaultPrevented || document.querySelector(OVERLAY) !== null) return;
    const target = event.target instanceof Element ? event.target : null;
    const within = (selector: string) => (target?.closest(selector) ?? null) !== null;
    const inTree = within("[data-tree-row]");
    const action = mediaAction(event, {
      inField: isField(event.target),
      inTree,
      inPreview: within("[data-preview]"),
      // Un mot de saut par frappe commencé a déjà pris l'espace (`defaultPrevented`).
      wordStarted: false,
    });
    if (action === null) return;
    // Un bouton hors de l'arborescence garde l'espace : il s'active lui-même.
    if (action === "media-play-pause" && !inTree && within("button")) return;
    event.preventDefault();
    if (action === "media-play-pause") {
      toggle();
      // Sur une entrée de l'arborescence, l'espace relâché cliquerait le bouton.
      window.addEventListener("keyup", (up) => up.preventDefault(), { once: true, capture: true });
    } else {
      seek(
        seekTarget(el.currentTime, action === "media-back" ? -SEEK_STEP : SEEK_STEP, el.duration),
      );
    }
  });
  useEffect(() => {
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [failed]);

  if (failed) {
    return (
      <Message>
        <p role="alert">{t("media.unreadable")}</p>
        <Button variant="outline" size="sm" onClick={onOpenDefault}>
          {t("media.openDefault")}
        </Button>
      </Message>
    );
  }

  const element = {
    ref: setMedia,
    preload: "metadata" as const,
    onPlay: () => setPlaying(true),
    onPause: () => setPlaying(false),
    onEnded: () => setPlaying(false),
    onTimeUpdate: (event: { currentTarget: HTMLMediaElement }) => {
      setCurrent(event.currentTarget.currentTime);
      setLoaded(bufferedEnd(event.currentTarget.buffered, event.currentTarget.currentTime));
    },
    onProgress: (event: { currentTarget: HTMLMediaElement }) =>
      setLoaded(bufferedEnd(event.currentTarget.buffered, event.currentTarget.currentTime)),
    onDurationChange: (event: { currentTarget: HTMLMediaElement }) => {
      const value = event.currentTarget.duration;
      setDuration(Number.isFinite(value) ? value : 0);
    },
    onLoadedMetadata: (event: { currentTarget: HTMLMediaElement }) => {
      const el = event.currentTarget;
      const value = Number.isFinite(el.duration) ? el.duration : 0;
      setDuration(value);
      setLoaded(bufferedEnd(el.buffered, el.currentTime));
      const video = el instanceof HTMLVideoElement ? el : null;
      // WebKit ne décode aucune image avec `preload="metadata"` avant une recherche : un saut
      // infime, sans lancer la lecture, affiche la première image au lieu d'un cadre noir.
      if (video !== null && video.currentTime === 0) video.currentTime = FIRST_FRAME_TIME;
      onInfo({ duration: value, width: video?.videoWidth ?? 0, height: video?.videoHeight ?? 0 });
    },
    // Le fichier a été libéré (`load()` sans source) : retour au début, en pause.
    onEmptied: () => {
      setPlaying(false);
      setCurrent(0);
      setLoaded(0);
    },
    onError: (event: { currentTarget: HTMLMediaElement }) => {
      if (event.currentTarget.getAttribute("src") !== null) setFailed(true);
    },
  };

  const shown = drag ?? current;
  const percent = (value: number) => (duration > 0 ? Math.min(100, (value / duration) * 100) : 0);
  const timeFrom = (event: PointerEvent<HTMLElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    return timeAt(event.clientX, rect.left, rect.width, duration);
  };
  const VolumeIcon = muted || volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;
  const canFullscreen = kind === "video" && document.fullscreenEnabled;
  const playHint = shortcutHint("media-play-pause");

  const controls = (
    <div
      data-media-controls
      className="flex h-12 shrink-0 items-center gap-2 border-t border-hairline bg-canvas px-3 pointer-coarse:h-14"
    >
      <BarButton
        label={t(playing ? "media.pause" : "media.play", { shortcut: playHint })}
        onClick={toggle}
      >
        {playing ? <Pause /> : <Play />}
      </BarButton>
      <span className="shrink-0 font-mono text-caption-mono text-body tabular-nums">
        {formatTime(shown)} / {formatTime(duration)}
      </span>
      <div
        role="slider"
        tabIndex={0}
        aria-label={t("media.position")}
        aria-valuemin={0}
        aria-valuemax={Math.floor(duration)}
        aria-valuenow={Math.floor(shown)}
        aria-valuetext={t("media.positionText", {
          current: formatTime(shown),
          total: formatTime(duration),
        })}
        data-dragging={drag !== null || undefined}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          setDrag(timeFrom(event));
        }}
        onPointerMove={(event) => {
          if (drag !== null) setDrag(timeFrom(event));
        }}
        onPointerUp={(event) => {
          if (drag === null) return;
          seek(timeFrom(event));
          setDrag(null);
        }}
        onPointerCancel={() => setDrag(null)}
        className="group relative h-6 min-w-16 flex-1 cursor-pointer touch-none rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-hairline-strong pointer-coarse:h-11"
      >
        <div className="absolute inset-x-0 top-1/2 h-1 -translate-y-1/2 overflow-hidden rounded-full bg-hairline">
          <div
            className="absolute inset-y-0 left-0 bg-hairline-strong"
            style={{ width: `${percent(loaded)}%` }}
          />
          <div
            className="absolute inset-y-0 left-0 bg-primary"
            style={{ width: `${percent(shown)}%` }}
          />
        </div>
        <div
          className="absolute top-1/2 size-3 -translate-x-1/2 -translate-y-1/2 rounded-full bg-primary opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100 group-data-dragging:opacity-100 pointer-coarse:opacity-100 motion-safe:transition-opacity motion-safe:duration-150"
          style={{ left: `${percent(shown)}%` }}
        />
      </div>
      <BarButton
        label={t(muted ? "media.unmute" : "media.mute")}
        onClick={() => setMuted((value) => !value)}
      >
        <VolumeIcon />
      </BarButton>
      <input
        type="range"
        min={0}
        max={1}
        step={0.05}
        value={muted ? 0 : volume}
        aria-label={t("media.volume")}
        onChange={(event) => {
          const value = Number(event.target.value);
          setVolume(value);
          setMuted(value === 0);
        }}
        className="w-18 shrink-0 cursor-pointer accent-primary pointer-coarse:h-11"
      />
      <DropdownMenu>
        <Tooltip>
          <TooltipTrigger asChild>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost"
                size="sm"
                aria-label={t("media.speedMenu")}
                className="shrink-0 text-ink tabular-nums pointer-coarse:h-11 pointer-coarse:min-w-11"
              >
                {speedLabel(rate, i18n.language)}
              </Button>
            </DropdownMenuTrigger>
          </TooltipTrigger>
          <TooltipContent side="top">
            {t("media.speed", { speed: speedLabel(rate, i18n.language) })}
          </TooltipContent>
        </Tooltip>
        <DropdownMenuContent side="top" align="end">
          <DropdownMenuRadioGroup
            value={String(rate)}
            onValueChange={(value) => setRate(Number(value))}
          >
            {SPEEDS.map((speed) => (
              <DropdownMenuRadioItem key={speed} value={String(speed)}>
                {speedLabel(speed, i18n.language)}
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>
      <BarButton
        label={t("media.back", { shortcut: shortcutHint("media-back") })}
        onClick={() => seek(seekTarget(current, -SEEK_STEP, duration))}
      >
        <span aria-hidden className="text-caption-mono">
          −5
        </span>
      </BarButton>
      <BarButton
        label={t("media.forward", { shortcut: shortcutHint("media-forward") })}
        onClick={() => seek(seekTarget(current, SEEK_STEP, duration))}
      >
        <span aria-hidden className="text-caption-mono">
          +5
        </span>
      </BarButton>
      {canFullscreen && (
        <BarButton
          label={t(fullscreen ? "media.exitFullscreen" : "media.fullscreen")}
          onClick={() => {
            if (document.fullscreenElement !== null) void document.exitFullscreen();
            else void playerRef.current?.requestFullscreen();
          }}
        >
          {fullscreen ? <Minimize /> : <Maximize />}
        </BarButton>
      )}
    </div>
  );

  if (kind === "audio") {
    return (
      <div ref={playerRef} className="flex min-h-0 min-w-0 flex-1 bg-canvas">
        <div className="m-auto flex w-full max-w-140 flex-col items-center gap-4 px-4">
          <Music className="size-16 text-mute" aria-hidden />
          <p className="max-w-full truncate text-body-md text-ink" title={name}>
            {name}
          </p>
          <audio {...element} aria-label={t("media.player", { name })} className="hidden" />
          <div className="w-full overflow-hidden rounded-md border border-hairline">{controls}</div>
        </div>
      </div>
    );
  }
  return (
    <div ref={playerRef} className="flex min-h-0 min-w-0 flex-1 flex-col bg-canvas">
      <div className="flex min-h-0 flex-1 items-center justify-center">
        <video
          {...element}
          playsInline
          aria-label={t("media.player", { name })}
          onClick={toggle}
          className={cn(
            "max-h-full max-w-full cursor-pointer object-contain",
            fullscreen && "size-full",
          )}
        />
      </div>
      {controls}
    </div>
  );
}
