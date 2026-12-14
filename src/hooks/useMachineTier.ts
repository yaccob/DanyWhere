import { useEffect, useState } from "react";
import { commands } from "@/bindings";
import type { MachineTier } from "@/lib/models/catalog";
import { useSettings } from "./useSettings";

/**
 * Benchmark tier: "accelerated" when there's a GPU and CPU isn't forced.
 * Whether there's a GPU is what the speech helper sees
 * (`get_speech_devices`): a discrete or an integrated GPU, never a virtual
 * one, and none where no helper runs. Not transcribe.cpp's device list.
 */
export const useMachineTier = (): MachineTier => {
  const { getSetting } = useSettings();
  const accelerator = getSetting("transcribe_accelerator");
  const [hasGpu, setHasGpu] = useState(true);
  useEffect(() => {
    commands
      .getSpeechDevices()
      .then((devices) => setHasGpu(devices.gpu))
      .catch(() => setHasGpu(false));
  }, []);
  return hasGpu && accelerator !== "cpu" ? "accelerated" : "cpu";
};
