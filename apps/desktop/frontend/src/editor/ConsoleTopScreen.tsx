import { useId, type CSSProperties } from "react";
import type { AgentState, Locale, PageConfig } from "../app/types";
import { StreamChatFeed } from "../stream-chat/StreamChatFeed";
import type { StreamChatSnapshot } from "../stream-chat/types";
import { ExtensionPreview } from "../extensions/ExtensionPreview";
import { type Data, number, string, record, list, Label, Icon } from "./ScreenPrimitives";
import { Media } from "./MediaScreen";
import { Lyrics } from "./LyricsScreen";
import { Audio } from "./AudioScreen";
import { System } from "./SystemScreen";

export function dashboardMode(page: PageConfig, media: Data): string {
  return !page.dashboard || page.dashboard === "auto" ? (media.title ? "media" : "apps") : page.dashboard;
}

export function ConsoleTopScreen({
  page,
  status,
  locale,
}: {
  page: PageConfig;
  status: AgentState | null;
  locale: Locale;
}) {
  const fr = locale === "fr",
    snapshot = record(status?.snapshot),
    media = record(snapshot.media),
    lyrics = record(snapshot.lyrics);
  const mode = dashboardMode(page, media),
    frame = mode === "frame";
  const id = useId();
  const accent = /^#[0-9a-f]{6}$/i.test(string(page.accent))
    ? string(page.accent)
    : /^#[0-9a-f]{6}$/i.test(string(media.accent))
      ? string(media.accent)
      : /spotify/i.test(string(media.app))
        ? "#1ed760"
        : /music/i.test(string(media.app))
          ? "#fa3d58"
          : "#66cb10";
  const notifications = list(snapshot.notifications).map(record);
  const count = number(snapshot.notification_count) ?? notifications.length;
  const apps = list(snapshot.apps)
    .map((item) => string(item))
    .filter(Boolean);
  const date = new Intl.DateTimeFormat(fr ? "fr-FR" : "en-US", { month: "long", day: "numeric" }).format(
    new Date(),
  );
  const clock = string(snapshot.time, "—");
  return (
    <section
      className="device-top-screen console-top-faithful"
      aria-label={fr ? "Aperçu de l’écran supérieur" : "Top screen preview"}
      data-dashboard={mode}
      style={{ "--media-accent": accent } as CSSProperties}
    >
      <svg
        viewBox="0 0 400 240"
        width="100%"
        height="100%"
        role="img"
        aria-label={fr ? "Écran supérieur de la console" : "Console top screen"}
      >
        <defs>
          <linearGradient id={id} x2="0" y2="1">
            <stop
              stopColor={mode === "media" || mode === "lyrics" || frame ? accent : "#0d0d0f"}
              stopOpacity={mode === "media" || mode === "lyrics" || frame ? 0.2 : 1}
            />
            <stop offset="1" stopColor="#0d0d0f" />
          </linearGradient>
        </defs>
        <rect width={400} height={240} fill="#0d0d0f" />
        <rect width={400} height={240} fill={`url(#${id})`} />
        {mode === "media" || frame ? (
          <Media key={number(media.art) ?? 0} media={media} frame={frame} fr={fr} />
        ) : mode === "lyrics" ? (
          <Lyrics media={media} lyrics={lyrics} page={page} fr={fr} />
        ) : mode === "audio" ? (
          <Audio snapshot={snapshot} media={media} fr={fr} />
        ) : mode === "system" ? (
          <System snapshot={snapshot} fr={fr} />
        ) : mode === "notifications" ? (
          <g>
            <Label x={16} y={40} width={365} size={20} bold color="#f6f6f7">
              Notifications
            </Label>
            {notifications.length ? (
              notifications.slice(0, 3).map((item, i) => (
                <g key={i}>
                  <rect x={12} y={72 + i * 51} width={376} height={46} rx={8} fill="#1a1a1e" />
                  <Icon name="chat" x={23} y={85 + i * 51} color="#ffb020" />
                  <Label x={50} y={76 + i * 51} width={325} bold>
                    {string(item.app, "Notification")}
                  </Label>
                  <Label x={50} y={95 + i * 51} width={325} size={12.6}>
                    {string(item.title)}
                  </Label>
                </g>
              ))
            ) : (
              <Label x={20} y={124} width={360} align="center">
                {fr ? "Aucune notification" : "No notifications"}
              </Label>
            )}
          </g>
        ) : mode === "stream_chat" ? (
          <foreignObject x={12} y={36} width={376} height={196}>
            <StreamChatFeed
              snapshot={snapshot.stream_chat as StreamChatSnapshot | undefined}
              locale={locale}
              console
            />
          </foreignObject>
        ) : mode.startsWith("ext:") ? (
          <foreignObject x={12} y={36} width={376} height={196}>
            <ExtensionPreview dashboard={mode} status={status} locale={locale} />
          </foreignObject>
        ) : (
          <g>
            <rect x={12} y={36} width={376} height={196} rx={10} fill="#1a1a1e" />
            <Icon name="app" x={27} y={54} size={28} />
            <Label x={68} y={49} width={300} size={12.6}>
              {fr ? "APPLICATION ACTIVE" : "FOREGROUND"}
            </Label>
            <Label x={68} y={67} width={300} size={20} bold color="#f6f6f7">
              {string(snapshot.active_app, fr ? "Aucune application" : "No application")}
            </Label>
            {apps.slice(0, 4).map((app, i) => (
              <Label key={i} x={28} y={110 + i * 26} width={342}>
                {app}
              </Label>
            ))}
          </g>
        )}
        {!frame ? (
          <g>
            <Label x={12} y={7} width={85} size={20} bold color="#f6f6f7">
              {clock}
            </Label>
            <Label x={109} y={11} width={130} size={13.8} align="center">
              {date}
            </Label>
            <rect x={247} y={7} width={count ? 99 : 141} height={18} rx={9} fill="#1a1a1e" />
            <circle cx={256} cy={16} r={3} fill={status?.clients.length ? "#45c995" : "#a2a2aa"} />
            <Label x={265} y={8} width={count ? 78 : 115} size={12.6}>
              {status?.clients.length ? (fr ? "Connecté" : "Connected") : fr ? "Aperçu" : "Preview"}
            </Label>
            {count > 0 && (
              <g>
                <Icon name="chat" x={354} y={10} size={12} color="#ffb020" />
                <Label x={370} y={8} width={22} size={12.6}>
                  {count}
                </Label>
              </g>
            )}
          </g>
        ) : (
          <Label x={302} y={16} width={82} align="right" size={13.8}>
            {clock}
          </Label>
        )}
      </svg>
    </section>
  );
}

export { mediaTime } from "./ScreenPrimitives";
