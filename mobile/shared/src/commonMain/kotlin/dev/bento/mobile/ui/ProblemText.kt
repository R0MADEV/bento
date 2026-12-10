package dev.bento.mobile.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.problem_failed
import dev.bento.mobile.resources.problem_service_failed
import dev.bento.mobile.resources.problem_invalid_link
import dev.bento.mobile.resources.problem_unreachable
import dev.bento.mobile.resources.problem_wrong_token
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

private fun Problem.text(): StringResource = when (this) {
    Problem.InvalidLink -> Res.string.problem_invalid_link
    Problem.WrongToken -> Res.string.problem_wrong_token
    Problem.Unreachable -> Res.string.problem_unreachable
    Problem.Failed -> Res.string.problem_failed
    Problem.ServiceFailed -> Res.string.problem_service_failed
}

@Composable
internal fun ProblemText(problem: Problem, modifier: Modifier = Modifier) {
    Text(stringResource(problem.text()), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium, modifier = modifier)
}
