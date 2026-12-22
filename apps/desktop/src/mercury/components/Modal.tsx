import { type ReactNode, useEffect, useRef } from "react";

interface ModalProps {
  label: string;
  width?: number;
  testId?: string;
  onClose: () => void;
  children: ReactNode;
}

/** A native modal: it sits above the shell's dock and keeps the keyboard inside. */
export function Modal({ label, width = 380, testId, onClose, children }: ModalProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (!ref.current?.open) ref.current?.showModal();
  }, []);
  return (
    <dialog
      ref={ref}
      className="panel-card modal"
      style={{ width }}
      aria-label={label}
      data-testid={testId}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      {children}
    </dialog>
  );
}
