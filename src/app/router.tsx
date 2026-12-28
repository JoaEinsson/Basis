import { tr } from "../lib/i18n";
import {
  Link,
  Navigate,
  createHashRouter,
  useRouteError,
} from "react-router-dom";
import { AppShell } from "../components/shell/AppShell";
import { AlbumDetail } from "../pages/AlbumDetail";
import { ArtistDetail } from "../pages/ArtistDetail";
import { GenericView } from "../pages/GenericView";
import { Home } from "../pages/Home";
import { Onboarding } from "../pages/Onboarding";
import { SearchView } from "../pages/SearchView";

function RouteErrorPage() {
  const error = useRouteError();
  if (error instanceof Error) console.error("Basis route error", error);

  return (
    <main className="fatal-error" role="alert">
      <p className="eyebrow">Basis</p>
      <h1>{tr("Could not open this view.")}</h1>
      <p>{tr("Return to the library or reload this view.")}</p>
      <div className="fatal-error-actions">
        <Link to="/home">{tr("Go to library")}</Link>
        <button type="button" onClick={() => window.location.reload()}>
          {tr("Reload")}
        </button>
      </div>
    </main>
  );
}

const loadReport = async () => ({
  Component: (await import("../pages/Insights")).Insights,
});

export const router = createHashRouter([
  {
    path: "/",
    element: <AppShell />,
    errorElement: <RouteErrorPage />,
    children: [
      {
        index: true,
        element: <Navigate to="/onboarding" replace />,
      },
      {
        path: "onboarding",
        element: <Onboarding />,
      },
      {
        path: "home",
        element: <Home />,
      },
      {
        path: "views/:viewId",
        element: <GenericView />,
      },
      {
        path: "search",
        element: <SearchView />,
      },
      {
        path: "albums/:albumKey",
        element: <AlbumDetail />,
      },
      {
        path: "artists/:artistKey",
        element: <ArtistDetail />,
      },
      { path: "insights", lazy: loadReport },
      { path: "history", lazy: loadReport },
      {
        path: "playlists",
        lazy: async () => ({
          Component: (await import("../pages/Playlists")).Playlists,
        }),
      },
      {
        path: "playlists/:playlistId",
        lazy: async () => ({
          Component: (await import("../pages/Playlists")).Playlists,
        }),
      },
      {
        path: "now-playing",
        lazy: async () => ({
          Component: (await import("../pages/NowPlaying")).NowPlaying,
        }),
      },
      {
        path: "settings",
        lazy: async () => ({
          Component: (await import("../pages/Settings")).Settings,
        }),
      },
    ],
  },
]);
