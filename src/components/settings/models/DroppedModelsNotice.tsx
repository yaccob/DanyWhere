import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { notify } from "@/stores/noticeStore";
import { Loader2, Trash2, TriangleAlert } from "lucide-react";
import { Button } from "../../ui/Button";
import { commands, type DroppedModel } from "@/bindings";
import { useModelSize } from "@/hooks/useModelSize";

/**
 * DanyWhere (the user's 173 a): names the model files in the models folder
 * that DanyWhere no longer runs (Whisper files in the old .bin format,
 * models of other families placed by hand) and offers to delete them. They
 * are no models in the list any more; a choice that named one was given up
 * at the start, with a notice.
 */
const DroppedModelsNotice: React.FC = () => {
  const { t } = useTranslation();
  const modelSize = useModelSize();
  const [dropped, setDropped] = useState<DroppedModel[]>([]);
  const [deleting, setDeleting] = useState(false);

  useEffect(() => {
    commands.getDroppedModels().then(setDropped);
  }, []);

  if (dropped.length === 0) return null;

  const size = modelSize(
    dropped.reduce((sum, m) => sum + Number(m.size_mb), 0),
  );
  const models = dropped.map((m) => m.name).join(", ");

  const handleDelete = async () => {
    setDeleting(true);
    let deleted = 0;
    for (const model of dropped) {
      const result = await commands.deleteDroppedModel(model.id);
      if (result.status === "ok") deleted += 1;
    }
    setDropped(await commands.getDroppedModels());
    setDeleting(false);

    if (deleted < dropped.length) {
      notify({
        cause: "person",
        title: t("settings.models.retiredNotice.deleteFailed"),
      });
    }
  };

  return (
    <div
      role="status"
      className="flex items-center gap-3 rounded-lg border border-transparent bg-warning-wash px-3 py-2.5"
    >
      <TriangleAlert className="h-5 w-5 shrink-0 text-warning" />
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium leading-5">
          {t("settings.models.droppedNotice.title")}
        </p>
        <p className="text-sm leading-5 text-ink-2">
          {t("settings.models.droppedNotice.description", { models, size })}
        </p>
      </div>
      <Button
        variant="warning"
        size="md"
        onClick={handleDelete}
        disabled={deleting}
        className="shrink-0 flex items-center gap-1.5"
      >
        {deleting ? (
          <Loader2 className="w-3.5 h-3.5 animate-spin" />
        ) : (
          <Trash2 className="w-3.5 h-3.5" />
        )}
        {t("settings.models.retiredNotice.delete")}
      </Button>
    </div>
  );
};

export default DroppedModelsNotice;
