import { tr } from "../lib/i18n";
import { FolderOpen } from "lucide-react";
import { RecentFolders } from "../components/library/RecentFolders";
import { Navigate } from "react-router-dom";
import { useLibraryContext } from "../components/shell/LibraryContext";

export function Onboarding() {
  const {
    library,
    chooseLibrary,
    choosingLibrary,
    libraryError,
    recentLibraries,
  } = useLibraryContext();

  if (library !== null) {
    return <Navigate to="/views/builtin%3Aalbums" replace />;
  }

  return (
    <section className="page library-empty" aria-labelledby="library-title">
      <p className="page-kicker">Basis</p>
      <h1 id="library-title">{tr("Library")}</h1>
      <div className="quiet-state">
        <h2>
          {recentLibraries?.length
            ? tr("Music folder unavailable")
            : tr("No music folder added.")}
        </h2>
        {libraryError && (
          <p className="inline-error" role="alert">
            {libraryError}
          </p>
        )}
        <button
          className="primary-action"
          type="button"
          onClick={() => void chooseLibrary()}
          disabled={choosingLibrary}
        >
          <FolderOpen aria-hidden="true" size={17} />
          {choosingLibrary ? tr("Opening…") : tr("Add folder")}
        </button>
        <RecentFolders />
      </div>
    </section>
  );
}
