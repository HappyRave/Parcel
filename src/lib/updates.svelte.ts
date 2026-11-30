import { type UpdateInfo, updateCheck } from "$lib/api";
import { change, settings } from "$lib/settings.svelte";

/** The update offered in the dialog, and the state of the last check. */
export const updates = $state({
  offer: null as UpdateInfo | null,
  checking: false,
  /** Outcome of the last manual check, for Settings: "up to date" or the error. */
  result: null as string | null,
});

/**
 * Looks for a newer release and offers it. Startup checks (`manual` false) honour
 * `skippedUpdate` and only log errors; manual checks always offer and report.
 */
export async function checkForUpdates(manual: boolean) {
  if (updates.checking) {
    return;
  }
  updates.checking = true;
  if (manual) {
    updates.result = null;
  }
  try {
    const found = await updateCheck(manual);
    if (!found) {
      if (manual) {
        updates.result = "Parcel is up to date.";
      }
      return;
    }
    if (manual || settings.skippedUpdate !== found.version) {
      updates.offer = found;
    }
  } catch (e) {
    if (manual) {
      updates.result = String(e);
    } else {
      console.error("parcel: update check failed:", e);
    }
  } finally {
    updates.checking = false;
  }
}

export function skipOffer() {
  if (updates.offer) {
    change({ skippedUpdate: updates.offer.version });
  }
  updates.offer = null;
}

export function dismissOffer() {
  updates.offer = null;
}
