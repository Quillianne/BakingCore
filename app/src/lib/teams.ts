import type { Match, Team } from "../../../sdk/typescript/src/rl.ts";

/** Those of the game, which the app shows with its own blue and orange. */
const STANDARD: Record<string, string> = { "#1873ff": "var(--blue)", "#c26418": "var(--orange)" };

/** The colour of a team, and what can be read on it. */
export interface TeamColors {
  ground: string;
  text: string;
}

export function teamColors({ primaryColor }: Team): TeamColors {
  const standard = STANDARD[primaryColor.toLowerCase()];
  if (standard) {
    return { ground: standard, text: standard === "var(--blue)" ? "var(--paper)" : "var(--ink)" };
  }
  return { ground: primaryColor, text: isLight(primaryColor) ? "var(--ink)" : "var(--paper)" };
}

/** Black is easier to read than white on this colour, as WCAG counts it. */
function isLight(color: string): boolean {
  const channels = /^#(..)(..)(..)$/.exec(color)?.slice(1) ?? [];
  const [red = 0, green = 0, blue = 0] = channels.map((channel) => {
    const value = Number.parseInt(channel, 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue > 0.18;
}

/** What is left to play, or what was played of the overtime. */
export function clockText({ clock }: Match): string {
  const seconds = Math.abs(clock.seconds);
  const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  return clock.overtime ? `+${time}` : time;
}
