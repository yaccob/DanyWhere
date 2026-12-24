import React from "react";
import { FieldSection } from "./FieldSection";
import { NewExitField } from "./NewExitField";

/**
 * DanyWhere: what the field at a circle holds, one `FieldSection` each: so
 * far a new exit from it (`NewExitField`).
 */
export const CircleField: React.FC<
  React.ComponentProps<typeof NewExitField>
> = (props) => (
  <div className="space-y-2" data-testid="workflow-circle">
    <FieldSection>
      <NewExitField {...props} />
    </FieldSection>
  </div>
);
