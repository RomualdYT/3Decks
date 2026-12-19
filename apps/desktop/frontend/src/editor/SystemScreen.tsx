import { type Data, number, string, Label, Track } from "./ScreenPrimitives";

export function System({ snapshot, fr }: { snapshot: Data; fr: boolean }) {
  const cpu = number(snapshot.cpu),
    memory = number(snapshot.memory);
  const busy = (cpu ?? 0) >= 75 || (memory ?? 0) >= 85;
  const cards = [
    {
      x: 12,
      y: 69,
      label: "CPU",
      value: cpu === null ? "—" : `${cpu}%`,
      ratio: cpu,
      detail: fr ? "Processeur" : "Processor",
    },
    {
      x: 206,
      y: 69,
      label: fr ? "Mémoire" : "Memory",
      value: memory === null ? "—" : `${memory}%`,
      ratio: memory,
      detail:
        number(snapshot.memory_total_mb) === null
          ? ""
          : `${((number(snapshot.memory_used_mb) ?? 0) / 1024).toFixed(1)} / ${((number(snapshot.memory_total_mb) ?? 0) / 1024).toFixed(1)} GB`,
    },
    {
      x: 12,
      y: 141,
      label: fr ? "Réseau" : "Network",
      value:
        number(snapshot.network_down_kbps) === null
          ? "—"
          : `↓ ${Math.round(number(snapshot.network_down_kbps)!)} KB/s`,
      ratio: null,
      detail:
        number(snapshot.network_up_kbps) === null
          ? ""
          : `↑ ${Math.round(number(snapshot.network_up_kbps)!)} KB/s`,
    },
    {
      x: 206,
      y: 141,
      label: fr ? "Stockage" : "Storage",
      value: number(snapshot.disk) === null ? "—" : `${snapshot.disk}%`,
      ratio: number(snapshot.disk),
      detail:
        number(snapshot.disk_free_mb) === null
          ? ""
          : `${Math.round(number(snapshot.disk_free_mb)! / 1024)} GB ${fr ? "libres" : "free"}`,
    },
  ];
  return (
    <g>
      <rect x={12} y={36} width={376} height={27} rx={9} fill={busy ? "#403319" : "#173325"} />
      <Label x={24} y={41} width={350} color="#f6f6f7">
        {cpu === null && memory === null
          ? fr
            ? "En attente des mesures"
            : "Waiting for metrics"
          : busy
            ? fr
              ? "Ordinateur sollicité"
              : "Computer busy"
            : fr
              ? "Tout fonctionne bien"
              : "Running smoothly"}
      </Label>
      {cards.map((card) => (
        <g key={card.label}>
          <rect x={card.x} y={card.y} width={182} height={66} rx={9} fill="#1a1a1e" />
          <Label x={card.x + 10} y={card.y + 4} width={162} size={12.6}>
            {card.label}
          </Label>
          <Label x={card.x + 10} y={card.y + 20} width={162} size={21} bold color="#f6f6f7">
            {card.value}
          </Label>
          <Label x={card.x + 10} y={card.y + 44} width={162} size={11.8}>
            {card.detail}
          </Label>
          {card.ratio !== null && (
            <Track x={card.x + 10} y={card.y + 60} width={162} ratio={card.ratio / 100} color="#66CB10" />
          )}
        </g>
      ))}
      <rect x={12} y={214} width={376} height={18} rx={7} fill="#1a1a1e" />
      <Label x={22} y={215} width={355} size={12.6}>
        {fr ? "Processus" : "Process"} · {string(snapshot.top_process, "—")}
      </Label>
    </g>
  );
}
