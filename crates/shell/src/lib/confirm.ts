/**
 * A yes-or-no question asked from anywhere in a window's chrome and answered
 * in the `overlay-confirm` webview, which floats above the page.
 * `useConfirmOverlay` shows the overlay and relays the question and the
 * answer.
 */

/** DOM event: a chrome caller asks. */
export const CONFIRM_REQUEST_EVENT = 'wis-confirm-request'
/** Tauri event: chrome -> surface, the question to show. */
export const CONFIRM_SHOW_EVENT = 'wis-confirm-show'
/** Tauri event: surface -> chrome, it mounted, so a missed question is shown again. */
export const CONFIRM_READY_EVENT = 'wis-confirm-ready'
/** Tauri event: surface -> chrome, the answer. */
export const CONFIRM_ANSWER_EVENT = 'wis-confirm-answer'

export interface ConfirmQuestion {
  title: string
  message: string
  confirmLabel: string
}

export interface ConfirmRequest {
  question: ConfirmQuestion
  answer: (confirmed: boolean) => void
}

export interface ShownQuestion extends ConfirmQuestion {
  id: string
  window: string
}

export interface ConfirmAnswer {
  id: string
  confirmed: boolean
}

/** Ask in this window; resolves true when confirmed. */
export function askConfirm(question: ConfirmQuestion): Promise<boolean> {
  return new Promise((answer) => {
    window.dispatchEvent(
      new CustomEvent<ConfirmRequest>(CONFIRM_REQUEST_EVENT, { detail: { question, answer } }),
    )
  })
}
