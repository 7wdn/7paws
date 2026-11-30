import type { AppSettings } from "./types";

export const CAPTURE_BACKGROUNDS: {
  value: AppSettings["captureBackground"];
  color: string;
}[] = [
  { value: "green", color: "#00ff00" },
  { value: "blue", color: "#0000ff" },
  { value: "magenta", color: "#ff00ff" },
];
