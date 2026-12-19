import { useEffect, useState } from "react";
import { agentApi } from "../api/client";
import { DeckIcon } from "../components/DeckIcon";
import { SpotifyIcon, AppleMusicIcon } from "../components/BrandIcons";
import { type Data, number, string, mediaTime, Label, Icon, Equalizer, Track } from "./ScreenPrimitives";

function useArtwork(token: number | null) {
  const [image, setImage] = useState<{ token: number; url: string } | null>(null);
  useEffect(() => {
    if (!token) return;
    const controller = new AbortController();
    let url: string | undefined;
    void agentApi
      .artwork(controller.signal)
      .then((blob) => {
        if (!blob || controller.signal.aborted) return;
        url = URL.createObjectURL(blob);
        setImage({ token, url });
      })
      .catch(() => {
        /* A missing image keeps the console's placeholder. */
      });
    return () => {
      controller.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [token]);
  return image?.token === token ? image.url : undefined;
}

export function Media({ media, frame, fr }: { media: Data; frame: boolean; fr: boolean }) {
  const image = useArtwork(number(media.art));
  if (!media.title)
    return (
      <g>
        <Icon name="music" x={180} y={94} size={40} color="#686872" />
        <Label x={30} y={162} width={340} align="center">
          {fr ? "Aucune lecture en cours" : "Nothing playing"}
        </Label>
      </g>
    );
  const art = frame ? 206 : 174,
    y = frame ? 17 : 48,
    x = frame ? 242 : 211,
    width = 384 - x;
  const app = string(media.app, fr ? "Musique" : "Music");
  const spotify = /spotify/i.test(app),
    apple = /apple|music/i.test(app);
  const position = number(media.position) ?? 0,
    duration = number(media.duration) ?? 0;
  const brandY = frame ? 35 : 49;
  return (
    <g>
      <rect
        x={14}
        y={y - 4}
        width={art + 8}
        height={art + 8}
        rx={8}
        fill="var(--media-accent)"
        opacity={0.16}
      />
      <rect
        x={18}
        y={y}
        width={art}
        height={art}
        rx={5}
        fill="#0d0d0f"
        stroke="var(--media-accent)"
        strokeOpacity={0.65}
      />
      {image ? (
        <image
          href={image}
          x={20}
          y={y + 2}
          width={art - 4}
          height={art - 4}
          preserveAspectRatio="xMidYMid meet"
        />
      ) : (
        <Icon name="music" x={18 + art * 0.3} y={y + art * 0.3} size={art * 0.4} />
      )}
      <rect
        x={x}
        y={brandY}
        width={Math.min(width, app.length * 7 + 30)}
        height={18}
        rx={9}
        fill="#0d0d0f"
        fillOpacity={0.65}
      />
      <g transform={`translate(${x + 2}, ${brandY + 1})`}>
        {spotify ? (
          <SpotifyIcon size={16} />
        ) : apple ? (
          <AppleMusicIcon size={16} />
        ) : (
          <DeckIcon name="music" size={16} />
        )}
      </g>
      <Label x={x + 22} y={brandY + 1} width={width - 22} size={12.6}>
        {app}
      </Label>
      <Label x={x} y={frame ? 60 : 74} width={width} size={20} color="#f6f6f7" bold>
        {string(media.title)}
      </Label>
      <Label x={x} y={frame ? 86 : 101} width={width} size={15.6}>
        {string(media.artist)}
      </Label>
      <Label x={x} y={frame ? 106 : 121} width={width} size={13.8} color="#868690">
        {string(media.album)}
      </Label>
      <Equalizer x={x} y={frame ? 133 : 151} width={width} height={33} playing={media.playing === true} />
      {duration > 0 && (
        <g>
          <Track x={x} y={frame ? 197 : 199} width={width} ratio={position / duration} />
          <Label x={x} y={208} width={width / 2} size={13.8}>
            {mediaTime(Math.min(position, duration))}
          </Label>
          <Label x={x + width / 2} y={208} width={width / 2} size={13.8} align="right">
            {mediaTime(duration)}
          </Label>
        </g>
      )}
    </g>
  );
}
