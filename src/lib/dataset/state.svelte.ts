import { isDatasetReady, importDataset, type ImportProgress } from "./client";

type Phase = "checking" | "needs_download" | "downloading" | "ready" | "error";

type DatasetStore = {
  phase: Phase;
  progress: ImportProgress | null;
  errorMessage: string | null;
};

export const dataset: DatasetStore = $state({
  phase: "checking",
  progress: null,
  errorMessage: null,
});

/** Run once on app start. Sets phase to "ready" or "needs_download". */
export async function checkDatasetStatus(): Promise<void> {
  if (typeof indexedDB === "undefined") return; // SSR
  dataset.phase = "checking";
  try {
    const ok = await isDatasetReady();
    dataset.phase = ok ? "ready" : "needs_download";
  } catch (err) {
    dataset.phase = "error";
    dataset.errorMessage = err instanceof Error ? err.message : String(err);
  }
}

export async function startDownload(): Promise<void> {
  if (dataset.phase === "downloading") return;

  dataset.phase = "downloading";
  dataset.errorMessage = null;
  dataset.progress = {
    stage: "downloading",
    bytesDownloaded: 0,
    bytesTotal: 0,
  };

  try {
    await importDataset({
      onProgress: (p) => {
        dataset.progress = p;
      },
    });
    dataset.phase = "ready";
  } catch (err) {
    dataset.phase = "error";
    dataset.errorMessage = err instanceof Error ? err.message : String(err);
  }
}
