import { Component, type ReactNode } from "react";

interface Props {
  /** What stopped, as the player knows it. */
  name?: string;
  /** A new value tries the view again by itself. */
  resetKey?: string | number;
  /** For something shown over the page: the card floats there too, and can be dismissed. */
  onClose?: () => void;
  children: ReactNode;
}

type State = { failure: { message: string } | null };

const BUTTON = "cursor-pointer rounded-6 border px-3 py-1.5 text-12 font-bold";

/** Keeps a crash inside the view it happened in. React offers this to class components only. */
export default class ErrorBoundary extends Component<Props, State> {
  state: State = { failure: null };

  static getDerivedStateFromError(error: unknown): State {
    // Anything can be thrown, `null` included.
    const message = error instanceof Error ? error.message || error.name : String(error);
    return { failure: { message } };
  }

  componentDidUpdate(before: Props, was: State) {
    // Not for a crash caused by the very change of key: that would crash twice for nothing.
    if (this.state.failure && was.failure && before.resetKey !== this.props.resetKey) this.reset();
  }

  reset = () => this.setState({ failure: null });

  render() {
    const { failure } = this.state;
    const { name, onClose, children } = this.props;
    if (!failure) return children;

    const card = (
      <section role="alert" className="orokin-card flex w-full max-w-md flex-col gap-2 p-4 shadow-xl">
        {name && <div className="orokin-eyebrow">{name}</div>}
        <h2 className="text-15 font-bold text-orokin-bright">Bir görünüm beklenmedik şekilde durdu</h2>
        <p className="text-12 text-muted">Uygulamanın geri kalanı çalışmaya devam ediyor.</p>
        <code className="line-clamp-4 rounded-6 border border-danger/40 bg-danger/10 px-2 py-1.5 text-11 break-words text-danger">
          {failure.message}
        </code>
        <div className="flex gap-2">
          <button type="button" className={`${BUTTON} border-orokin/70 bg-orokin/12 text-orokin-bright hover:bg-orokin/20`}
            onClick={this.reset}>Tekrar Dene</button>
          {onClose && (
            <button type="button" className={`${BUTTON} border-border text-muted hover:text-foreground`} onClick={onClose}>Kapat</button>
          )}
        </div>
      </section>
    );
    return onClose
      ? <div className="fixed inset-0 z-200 flex items-center justify-center bg-black/65 p-4">{card}</div>
      : <div className="flex h-full items-center justify-center p-4">{card}</div>;
  }
}
