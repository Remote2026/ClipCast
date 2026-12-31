import type { TopbarStyle } from "../types";

export const themeOptions: Array<{
  value: TopbarStyle;
  labelKey: "theme.mint" | "theme.midnight" | "theme.sunset" | "theme.graphite";
  swatch: string;
  check: string;
}> = [
  { value: "mint", labelKey: "theme.mint", swatch: "#0f8b7c", check: "#ffffff" },
  { value: "midnight", labelKey: "theme.midnight", swatch: "#182b2d", check: "#ffffff" },
  { value: "sunset", labelKey: "theme.sunset", swatch: "#d66b32", check: "#ffffff" },
  { value: "graphite", labelKey: "theme.graphite", swatch: "#818d89", check: "#ffffff" },
];
