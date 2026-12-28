import { tr } from "../lib/i18n";
import { Component, type ErrorInfo, type ReactNode } from "react";

interface AppErrorBoundaryProps {
  children: ReactNode;
}

interface AppErrorBoundaryState {
  error: Error | null;
}

export class AppErrorBoundary extends Component<
  AppErrorBoundaryProps,
  AppErrorBoundaryState
> {
  public state: AppErrorBoundaryState = { error: null };

  public static getDerivedStateFromError(error: Error): AppErrorBoundaryState {
    return { error };
  }

  public componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error("Basis render error", error, info);
  }

  public render(): ReactNode {
    if (this.state.error) {
      return (
        <main className="fatal-error" role="alert">
          <p className="eyebrow">Basis</p>
          <h1>{tr("Could not open the app.")}</h1>
          <p>
            {tr(
              "Reload Basis to try again. Your library files are not changed.",
            )}
          </p>
          <button type="button" onClick={() => window.location.reload()}>
            {tr("Reload")}
          </button>
        </main>
      );
    }

    return this.props.children;
  }
}
