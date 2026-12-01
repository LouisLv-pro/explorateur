import { useTranslation } from "react-i18next";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { DocumentRender } from "@/bindings";
import i18n from "@/i18n";
import { isAppError } from "@/lib/ipc";
import { previewUrl } from "@/lib/paths";

/** Document Word rendu : l'`iframe` lit le `Preview.html` du cache par le protocole `preview`. */
export function DocumentView({ render, name }: { render: DocumentRender; name: string }) {
  const { t } = useTranslation("preview");
  return (
    <iframe
      title={t("document.frameTitle", { name })}
      // Chemin vide : navigateur simulé (protocole `preview` absent), l'iframe reste vide
      // sans erreur de console.
      src={render.html ? previewUrl(convertFileSrc("", "preview"), render.html) : undefined}
      // Ni scripts ni même origine : le HTML vient d'un fichier que l'on n'a pas écrit.
      sandbox=""
      className="min-h-0 w-full min-w-0 flex-1 border-0 bg-canvas"
    />
  );
}

/** Message d'un rendu échoué : « document illisible » (Quick Look n'a rien produit) ou `other`. */
export function documentErrorMessage(error: unknown, other: (error: unknown) => string): string {
  return isAppError(error) && error.kind === "Unreadable"
    ? i18n.t("preview:document.unreadable")
    : other(error);
}
