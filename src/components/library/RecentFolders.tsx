import { FolderOpen } from "lucide-react";
import { tr } from "../../lib/i18n";
import { useLibraryContext } from "../shell/LibraryContext";
import { Button } from "../ui";

export function displayPath(path: string) {
  return path
    .replace(/^\\\\\?\\UNC\\/i, "\\\\")
    .replace(/^\\\\\?\\(?=[A-Za-z]:\\)/, "");
}

export function RecentFolders() {
  const {
    recentLibraries = [],
    library,
    chooseLibrary,
    choosingLibrary,
  } = useLibraryContext();
  const folders = recentLibraries.filter((path) => path !== library?.rootPath);
  if (!folders.length) return null;
  return (
    <section className="recent-folders" aria-label={tr("Recent folders")}>
      <h3>{tr("Recent folders")}</h3>
      {folders.map((path) => (
        <Button
          key={path}
          variant="text"
          title={displayPath(path)}
          disabled={choosingLibrary}
          onClick={() => void chooseLibrary(path)}
        >
          <FolderOpen aria-hidden size={16} />
          <span>{displayPath(path)}</span>
        </Button>
      ))}
    </section>
  );
}
