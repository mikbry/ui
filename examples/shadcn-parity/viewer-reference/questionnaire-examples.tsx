import { QuestionnaireAnimated } from "./examples/questionnaire-animated"
import { QuestionnaireCard } from "./examples/questionnaire-card"
import { QuestionnaireConditional } from "./examples/questionnaire-conditional"
import { QuestionnaireControlled } from "./examples/questionnaire-controlled"
import { QuestionnaireDemo } from "./examples/questionnaire-demo"
import { QuestionnaireDialog } from "./examples/questionnaire-dialog"
import { QuestionnaireFreeform } from "./examples/questionnaire-freeform"
import { QuestionnaireMultiple } from "./examples/questionnaire-multiple"
import { QuestionnaireNavigationState } from "./examples/questionnaire-navigation-state"
import { QuestionnaireProgressExample } from "./examples/questionnaire-progress"
import { QuestionnaireResume } from "./examples/questionnaire-resume"
import { QuestionnaireShortcuts } from "./examples/questionnaire-shortcuts"
import { QuestionnaireSkipExample } from "./examples/questionnaire-skip"
import { QuestionnaireValidation } from "./examples/questionnaire-validation"

export const questionnaireExamples = {
  demo: <QuestionnaireDemo />,
  multiple: <QuestionnaireMultiple />,
  freeform: <QuestionnaireFreeform />,
  skip: <QuestionnaireSkipExample />,
  shortcuts: <QuestionnaireShortcuts />,
  validation: <QuestionnaireValidation />,
  controlled: <QuestionnaireControlled />,
  resume: <QuestionnaireResume />,
  conditional: <QuestionnaireConditional />,
  "navigation-state": <QuestionnaireNavigationState />,
  progress: <QuestionnaireProgressExample />,
  animated: <QuestionnaireAnimated />,
  card: <QuestionnaireCard />,
  dialog: <QuestionnaireDialog />,
}
