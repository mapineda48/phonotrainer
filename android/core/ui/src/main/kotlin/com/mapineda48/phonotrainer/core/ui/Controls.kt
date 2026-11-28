package com.mapineda48.phonotrainer.core.ui

import androidx.annotation.DrawableRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.dismiss
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.tooling.preview.PreviewLightDark
import androidx.compose.ui.unit.dp
import com.mapineda48.phonotrainer.core.designsystem.component.ButtonEmphasis
import com.mapineda48.phonotrainer.core.designsystem.component.ButtonSize
import com.mapineda48.phonotrainer.core.designsystem.component.CardVariant
import com.mapineda48.phonotrainer.core.designsystem.component.PaperCard
import com.mapineda48.phonotrainer.core.designsystem.component.PhonoBaseButton
import com.mapineda48.phonotrainer.core.designsystem.component.PhonoPreviewSurface
import com.mapineda48.phonotrainer.core.designsystem.component.PhonoText
import com.mapineda48.phonotrainer.core.designsystem.component.SheetHandle
import com.mapineda48.phonotrainer.core.designsystem.component.focusRing
import com.mapineda48.phonotrainer.core.designsystem.icons.PhonoIcons
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoSizes
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoSpacing
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoTheme
import com.mapineda48.phonotrainer.core.designsystem.theme.SheetShape
import kotlinx.coroutines.launch

/**
 * Button emphasis (design 9.1): the primary action (ink fill, one per view), a secondary one (the default ring), a
 * tonal one (galley, "Next change"), a quiet text action, and the danger outline ("Remove": critical ring, ink words,
 * never red text or fill).
 */
enum class PhonoButtonKind { PRIMARY, SECONDARY, QUIET, TONAL, DANGER }

/**
 * The app's button (design 9.1): at least 48 dp (56 dp when [large]), a visible focus ring, 45 % when disabled. Icons
 * are decorative; a trailing arrow is [trailingIcon] = `PhonoIcons.ArrowRight`, never a text arrow (design 4.1).
 */
@Composable
fun PhonoButton(
  text: String,
  onClick: () -> Unit,
  modifier: Modifier = Modifier,
  kind: PhonoButtonKind = PhonoButtonKind.PRIMARY,
  enabled: Boolean = true,
  @DrawableRes leadingIcon: Int? = null,
  @DrawableRes trailingIcon: Int? = null,
  large: Boolean = false,
  busy: Boolean = false,
  fillWidth: Boolean = false,
) {
  val emphasis = when (kind) {
    PhonoButtonKind.PRIMARY -> ButtonEmphasis.PRIMARY
    PhonoButtonKind.SECONDARY -> ButtonEmphasis.SECONDARY
    PhonoButtonKind.QUIET -> ButtonEmphasis.QUIET
    PhonoButtonKind.TONAL -> ButtonEmphasis.TONAL
    PhonoButtonKind.DANGER -> ButtonEmphasis.DANGER
  }
  PhonoBaseButton(
    text = text,
    onClick = onClick,
    modifier = modifier,
    emphasis = emphasis,
    buttonSize = if (large) ButtonSize.LARGE else ButtonSize.MEDIUM,
    enabled = enabled,
    busy = busy,
    leadingIcon = leadingIcon ?: if (kind == PhonoButtonKind.DANGER) PhonoIcons.Remove else null,
    trailingIcon = trailingIcon,
    fillWidth = fillWidth,
  )
}

/**
 * A card of the app (design 9.1): a sheet of paper on the page with its depth; [variant] adds the stack, crop marks or
 * the alert bar; [onClick] makes the whole card one target.
 */
@Composable
fun PhonoCard(
  modifier: Modifier = Modifier,
  variant: CardVariant = CardVariant.PLAIN,
  onClick: (() -> Unit)? = null,
  content: @Composable ColumnScope.() -> Unit,
) {
  PaperCard(modifier = modifier, variant = variant, onClick = onClick, content = content)
}

/**
 * A modal bottom sheet of the app (design 9.9, 9.12): sheet paper with 28 dp top corners and its handle, the scrim of
 * the theme (46 % / 62 %), no tonal tint. [title] is announced as the pane's title.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PhonoSheet(
  onDismiss: () -> Unit,
  modifier: Modifier = Modifier,
  title: String? = null,
  content: @Composable ColumnScope.() -> Unit,
) {
  val colors = PhonoTheme.colors
  val state = rememberModalBottomSheetState()
  val scope = rememberCoroutineScope()
  // As Material's own handle and scrim do: the sheet slides away, then the caller is told.
  val hideThenDismiss: () -> Unit = {
    scope.launch { state.hide() }.invokeOnCompletion { if (!state.isVisible) onDismiss() }
  }
  ModalBottomSheet(
    onDismissRequest = onDismiss,
    modifier = modifier.then(if (title != null) Modifier.semantics { paneTitle = title } else Modifier),
    sheetState = state,
    shape = SheetShape,
    containerColor = colors.sheet,
    contentColor = colors.ink,
    tonalElevation = 0.dp,
    scrimColor = colors.scrim,
    // Material's handle slot wraps the handle in its own focusable control, whose focus the handle cannot see, so it
    // could not draw the app's focus ring (A-13): the sheet draws its own handle control instead.
    dragHandle = null,
  ) {
    SheetDragHandle(state, onDismiss = hideThenDismiss, modifier = Modifier.align(Alignment.CenterHorizontally))
    Column(
      modifier = Modifier.padding(horizontal = PhonoSpacing.gutter, vertical = PhonoSpacing.s8),
      content = content,
    )
  }
}

/**
 * The handle of [PhonoSheet] (design 9.9), the control Material 3 makes of a modal sheet's drag handle: a tap opens a
 * half-open sheet whole and dismisses an open one, and TalkBack offers "Dismiss" and "Expand" or "Collapse", Material's
 * actions. It sits in a 48 dp target with Material's own label, "Drag handle" (A-03, A-04; CR-A11Y-1), and draws the
 * app's focus ring when the keyboard, the D-pad or switch access reaches it (design 11, A-13). Dragging works anywhere
 * on the sheet, the handle included.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SheetDragHandle(state: SheetState, onDismiss: () -> Unit, modifier: Modifier = Modifier) {
  val scope = rememberCoroutineScope()
  val label = stringResource(R.string.ui_sheet_handle)
  val dismissLabel = stringResource(R.string.ui_sheet_dismiss)
  val expandLabel = stringResource(R.string.ui_sheet_expand)
  val collapseLabel = stringResource(R.string.ui_sheet_collapse)
  // Read here, so the handle's actions follow the sheet as it settles.
  val value = state.currentValue
  val halfOpenable = state.hasPartiallyExpandedState
  Box(
    modifier = modifier
      .testTag(UiTags.SHEET_HANDLE)
      .focusRing()
      .clickable(role = Role.Button) {
        when (value) {
          SheetValue.Expanded -> onDismiss()
          SheetValue.PartiallyExpanded -> scope.launch { state.expand() }
          SheetValue.Hidden -> scope.launch { state.show() }
        }
      }
      .semantics(mergeDescendants = true) {
        contentDescription = label
        dismiss(dismissLabel) {
          onDismiss()
          true
        }
        if (value == SheetValue.PartiallyExpanded) {
          expand(expandLabel) {
            scope.launch { state.expand() }
            true
          }
        } else if (halfOpenable) {
          collapse(collapseLabel) {
            scope.launch { state.partialExpand() }
            true
          }
        }
      }
      .sizeIn(minWidth = PhonoSizes.minTarget, minHeight = PhonoSizes.minTarget),
    contentAlignment = Alignment.Center,
  ) {
    SheetHandle()
  }
}

@PreviewLightDark
@Composable
internal fun ControlsPreview() {
  PhonoPreviewSurface {
    PhonoCard {
      PhonoText("Today's set", style = MaterialTheme.typography.titleLarge)
      PhonoButton(text = "Start", onClick = {}, large = true, fillWidth = true)
      PhonoButton(text = "From the start", onClick = {}, kind = PhonoButtonKind.SECONDARY)
      PhonoButton(text = "Next change", onClick = {}, kind = PhonoButtonKind.TONAL, trailingIcon = PhonoIcons.ArrowRight)
      PhonoButton(text = "Not now", onClick = {}, kind = PhonoButtonKind.QUIET)
      PhonoButton(text = "Remove", onClick = {}, kind = PhonoButtonKind.DANGER)
    }
    PhonoCard(variant = CardVariant.ALERT, onClick = {}) {
      PhonoText("Needs your attention", style = MaterialTheme.typography.titleLarge)
    }
  }
}
