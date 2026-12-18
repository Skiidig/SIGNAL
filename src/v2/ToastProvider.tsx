import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { ToastRegion, type ToastItem } from "./Primitives";

export type ToastTone = ToastItem["tone"];

type Notify = (tone: ToastTone, message: string) => void;

const ToastContext = createContext<Notify>(() => undefined);

const TOAST_TTL_MS = 3000;

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const nextId = useRef(1);
  const timers = useRef<Set<number>>(new Set());

  const notify = useCallback<Notify>((tone, message) => {
    const id = nextId.current++;
    setToasts((current) => [...current.slice(-2), { id, tone, message }]);
    const timer = window.setTimeout(() => {
      timers.current.delete(timer);
      setToasts((current) => current.filter((item) => item.id !== id));
    }, TOAST_TTL_MS);
    timers.current.add(timer);
  }, []);

  useEffect(
    () => () => {
      const pending = timers.current;
      pending.forEach((timer) => window.clearTimeout(timer));
      pending.clear();
    },
    [],
  );

  const value = useMemo(() => notify, [notify]);

  return (
    <ToastContext.Provider value={value}>
      {children}
      <ToastRegion toasts={toasts} />
    </ToastContext.Provider>
  );
}

export function useToast(): Notify {
  return useContext(ToastContext);
}
