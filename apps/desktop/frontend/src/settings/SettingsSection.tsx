import type { AgentState, DeckConfig, Locale, Schema } from "../app/types";
import type { CopyKey } from "../i18n/copy";
import { DeckIcon } from "../components/DeckIcon";
import { ConsoleConnectionIcon } from "../components/BrandIcons";

export interface SettingsProps {
  config: DeckConfig;
  schema: Schema;
  status: AgentState | null;
  locale: Locale;
  t: (key: CopyKey, values?: Record<string, string | number>) => string;
  update: (recipe: (draft: DeckConfig) => void) => void;
  onLocale: (locale: Locale) => void;
  scenes: string[];
  onScenes: (scenes: string[]) => void;
}

export function SettingsHeading({ icon, title, help }: { icon: string; title: string; help: string }) {
  return (
    <div className="settings-title">
      <span>
        {icon === "link" ? (
          <ConsoleConnectionIcon connected={false} size={24} />
        ) : (
          <DeckIcon name={icon} size={24} />
        )}
      </span>
      <div>
        <h1>{title}</h1>
        <p>{help}</p>
      </div>
    </div>
  );
}
