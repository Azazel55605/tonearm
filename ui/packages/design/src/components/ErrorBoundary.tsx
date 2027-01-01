import { Component, type ReactNode } from "react";
import { TriangleAlert } from "lucide-react";
import { Button } from "./Button";
import { EmptyState } from "./EmptyState";

export interface ErrorBoundaryProps {
  children: ReactNode;
  /** A page that failed is tried again when this changes, e.g. after going to another page. */
  resetKey?: unknown;
  title?: string;
  body?: string;
  /** Another way out, beside Try again. */
  action?: ReactNode;
  /** Replaces the whole message, e.g. with one a remote can use. */
  fallback?: (retry: () => void) => ReactNode;
}

interface State {
  failed: boolean;
  resetKey: unknown;
}

/**
 * Keeps a page that fails from taking the whole window with it: the page shows a message and
 * everything around it, such as the player and the navigation, goes on working.
 */
export class ErrorBoundary extends Component<ErrorBoundaryProps, State> {
  override state: State = { failed: false, resetKey: this.props.resetKey };

  static getDerivedStateFromError(): Partial<State> {
    return { failed: true };
  }

  static getDerivedStateFromProps(props: ErrorBoundaryProps, state: State): Partial<State> | null {
    return Object.is(props.resetKey, state.resetKey)
      ? null
      : { failed: false, resetKey: props.resetKey };
  }

  private retry = () => this.setState({ failed: false });

  override render() {
    if (!this.state.failed) return this.props.children;
    if (this.props.fallback) return this.props.fallback(this.retry);
    return (
      <div role="alert">
        <EmptyState
          icon={<TriangleAlert size={24} />}
          title={this.props.title ?? "This page stopped working"}
          body={this.props.body ?? "Something in it went wrong. The rest of Tonearm still works."}
          action={
            <div className="ta-empty__actions">
              <Button onClick={this.retry}>Try again</Button>
              {this.props.action}
            </div>
          }
        />
      </div>
    );
  }
}
