import bundledThemes from "./builtinTerminalThemes.json" with { type: "json" };
import {
  BUILTIN_TERMINAL_THEME,
  CORE_COLOR_KEYS,
  validateTerminalTheme,
  type TerminalTheme,
} from "./terminalTheme";

export const BUILTIN_TERMINAL_THEMES: readonly TerminalTheme[] = [
  BUILTIN_TERMINAL_THEME,
  ...bundledThemes.slice(1).map(validateTerminalTheme),
];

export function findBuiltinTerminalTheme(name: string): TerminalTheme | undefined {
  return BUILTIN_TERMINAL_THEMES.find((theme) => theme.name === name);
}

/// The built-in a theme's colours are, or undefined for an imported one.
/// Identity is the palette rather than the name so that an import called
/// "Dracula" that differs from the bundled one stays its own entry.
export function builtinTerminalThemeMatching(theme: TerminalTheme): TerminalTheme | undefined {
  return BUILTIN_TERMINAL_THEMES.find((builtin) => sameTerminalPalette(builtin, theme));
}

export function sameTerminalPalette(a: TerminalTheme, b: TerminalTheme): boolean {
  for (const key of CORE_COLOR_KEYS) {
    if (a.colors[key] !== b.colors[key]) return false;
  }
  return (a.colors.extendedAnsi ?? []).join(",") === (b.colors.extendedAnsi ?? []).join(",");
}
