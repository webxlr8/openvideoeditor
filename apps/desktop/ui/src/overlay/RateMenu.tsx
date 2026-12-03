// The playback rate menu (add-viewer-interaction-and-text-fills task 3.4): 0.5× to 2×, in the transport bar and the
// full-screen controls. Audio is heard at 1× only: until a licence-approved pitch-kept stretcher is chosen, other
// rates are muted, and the menu says so (add-workspace-modes-and-background-access task 2.3).

import type { TransportCommand } from "../bindings";
import { useT } from "../i18n";
import { Icon } from "../icons";
import { Dropdown } from "../Menu";
import { PLAYBACK_RATES, audibleAt, rateLabel } from "./rates";

export function RateMenu({
  rate,
  onTransport,
  testId = "rate",
  direction = "up",
}: {
  rate: number;
  onTransport: (c: TransportCommand) => void;
  testId?: string;
  direction?: "down" | "up";
}) {
  const t = useT();
  const muted = !audibleAt(rate);
  return (
    <span className="rate-menu" data-rate={rate}>
      <Dropdown
        testId={testId}
        label={rateLabel(rate)}
        direction={direction}
        align="left"
        items={PLAYBACK_RATES.map((r) => ({
          id: String(r),
          label: r === rate ? `✓ ${rateLabel(r)}` : rateLabel(r),
          hint: audibleAt(r) ? undefined : t("rate.mutedHint"),
          onSelect: () => onTransport({ kind: "setRate", rate: r }),
        }))}
      />
      {muted && (
        <span
          className="rate-muted"
          role="status"
          data-testid={`${testId}-muted`}
          title={t("rate.mutedNotice", { rate: rateLabel(rate) })}
          aria-label={t("rate.mutedNotice", { rate: rateLabel(rate) })}
        >
          <Icon name="mute" size={14} />
        </span>
      )}
    </span>
  );
}
