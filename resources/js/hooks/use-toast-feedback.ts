import { toast } from '@ui-sdk/react/toast';
import { useEffect, useRef } from 'react';

export type ToastFeedbackType = 'error' | 'warning' | 'info' | 'success';

const DEFAULT_DURATIONS: Record<ToastFeedbackType, number> = {
    error: 7000,
    warning: 6000,
    info: 4500,
    success: 4500,
};

export type ToastFeedbackAction = {
    label: string;
    onAction: () => void | Promise<unknown>;
};

export function showToastAlert(
    message: string,
    options?: {
        id?: string;
        type?: ToastFeedbackType;
        duration?: number;
        action?: ToastFeedbackAction;
        onClear?: () => void;
    },
): string {
    const type = options?.type ?? 'info';
    const duration = options?.duration ?? DEFAULT_DURATIONS[type];
    return toast[type](message, {
        ...(options?.id ? { id: options.id } : {}),
        duration,
        ...(options?.action ? { action: options.action } : {}),
        ...(options?.onClear
            ? {
                  onDismiss: () => {
                      options.onClear?.();
                  },
              }
            : {}),
    });
}

/**
 * Mirrors an inline page/section error or status string into a dismissible,
 * auto-expiring, pause-on-hover toast so layouts never jump or break.
 */
export function useToastAlert(
    message: string | null | undefined,
    options?: {
        id?: string;
        type?: ToastFeedbackType;
        duration?: number;
        action?: ToastFeedbackAction;
        onClear?: () => void;
        disabled?: boolean;
    },
): void {
    const type = options?.type ?? 'info';
    const duration = options?.duration ?? DEFAULT_DURATIONS[type];
    const id = options?.id;
    const disabled = options?.disabled ?? false;
    const actionRef = useRef(options?.action);
    const onClearRef = useRef(options?.onClear);
    actionRef.current = options?.action;
    onClearRef.current = options?.onClear;
    const shownIdRef = useRef<string | null>(null);
    const lastMessageRef = useRef<string>('');
    const dismissingRef = useRef(false);

    useEffect(() => {
        const text = typeof message === 'string' ? message.trim() : '';
        if (!text || disabled) {
            if (shownIdRef.current && !dismissingRef.current) {
                const prevId = shownIdRef.current;
                shownIdRef.current = null;
                lastMessageRef.current = '';
                dismissingRef.current = true;
                toast.dismiss(prevId);
                dismissingRef.current = false;
            }
            return;
        }
        if (lastMessageRef.current === text && shownIdRef.current !== null) {
            return;
        }
        lastMessageRef.current = text;
        const currentAction = actionRef.current;
        const toastId = toast[type](text, {
            ...(id ? { id } : shownIdRef.current ? { id: shownIdRef.current } : {}),
            duration,
            ...(currentAction
                ? {
                      action: {
                          label: currentAction.label,
                          onAction: () => {
                              const latest = actionRef.current;
                              return latest ? latest.onAction() : undefined;
                          },
                      },
                  }
                : {}),
            onDismiss: () => {
                if (dismissingRef.current) return;
                shownIdRef.current = null;
                lastMessageRef.current = '';
                onClearRef.current?.();
            },
        });
        shownIdRef.current = toastId;
    }, [message, type, duration, id, disabled]);

    useEffect(
        () => () => {
            if (shownIdRef.current && !id) {
                dismissingRef.current = true;
                toast.dismiss(shownIdRef.current);
                shownIdRef.current = null;
                dismissingRef.current = false;
            }
        },
        [id],
    );
}
