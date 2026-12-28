package dev.bento.mobile.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import dev.bento.mobile.data.DaemonClient
import dev.bento.mobile.data.reaches
import dev.bento.mobile.domain.PairingStore
import dev.bento.mobile.domain.Preferences
import dev.bento.mobile.domain.ReviewDestination
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.ui.jira.IssueModel
import dev.bento.mobile.ui.jira.IssueScreen
import dev.bento.mobile.ui.jira.JiraModel
import dev.bento.mobile.ui.jira.JiraScreen
import dev.bento.mobile.ui.list.TerminalListModel
import dev.bento.mobile.ui.list.TerminalListScreen
import dev.bento.mobile.ui.pairing.PairingModel
import dev.bento.mobile.ui.pairing.PairingScreen
import dev.bento.mobile.ui.review.ReviewModel
import dev.bento.mobile.ui.review.ReviewScreen
import dev.bento.mobile.ui.review.RunModel
import dev.bento.mobile.ui.review.RunScreen
import dev.bento.mobile.ui.terminal.TerminalScreen
import dev.bento.mobile.ui.tasks.AgentsModel
import dev.bento.mobile.ui.tasks.ChangesModel
import dev.bento.mobile.ui.tasks.TaskListModel
import dev.bento.mobile.ui.tasks.TaskListScreen
import dev.bento.mobile.ui.tasks.TaskScreen
import dev.bento.mobile.ui.tasks.taskName
import dev.bento.mobile.ui.terminal.TerminalSessionModel
import kotlinx.serialization.Serializable

@Serializable
private data object PairingRoute

@Serializable
private data object TerminalsRoute

@Serializable
private data class TerminalRoute(val id: String, val title: String)

@Serializable
private data object TasksRoute

@Serializable
private data object JiraRoute

@Serializable
private data object ReviewRoute

/** One review, by its [id]. */
@Serializable
private data class ReviewRunRoute(val id: String)

@Serializable
private data class JiraIssueRoute(val account: String, val key: String)

/** A task: [path] is its folder, [branch] the branch it is on, if any. */
@Serializable
private data class TaskRoute(val path: String, val branch: String?)

private val BentoColors = darkColorScheme(primary = Color(0xFFA78BFA), background = Color(0xFF0B0B12), surface = Color(0xFF12121C))

/** The app: pairing, then the Mac's terminals or its tasks (and a task's terminals), and
 *  one terminal, or the reviews and one review. The platforms only bring where the pairing ([store]) and the [preferences]
 *  are kept; everything else lives here. Each screen's model lives as long as its place in the back stack, so
 *  leaving a terminal closes its socket. */
@Composable
fun BentoApp(store: PairingStore, preferences: Preferences) {
    var pairing by remember { mutableStateOf(store.load()) }
    val client = remember(pairing) { pairing?.let(::DaemonClient) }
    DisposableEffect(client) { onDispose { client?.close() } }
    val navigation = rememberNavController()
    val start: Any = if (pairing == null) PairingRoute else TerminalsRoute
    val unpair = {
        store.clear()
        pairing = null
        navigation.navigate(PairingRoute) { popUpTo<TerminalsRoute> { inclusive = true } }
    }
    val enterTerminal = { terminal: Terminal -> navigation.navigate(TerminalRoute(terminal.id, terminal.title)) }
    val sections = Sections(navigation)

    val textScales = remember(preferences) { TextScales(preferences) }

    MaterialTheme(colorScheme = BentoColors) {
        CompositionLocalProvider(LocalTextScales provides textScales) {
            Surface {
                NavHost(navigation, startDestination = start) {
                    composable<PairingRoute> {
                        PairingScreen(
                            model = viewModel { PairingModel(store) { pairing -> reaches(pairing) } },
                            onPaired = { paired ->
                                pairing = paired
                                navigation.navigate(TerminalsRoute) { popUpTo<PairingRoute> { inclusive = true } }
                            },
                        )
                    }
                    composable<TerminalsRoute> {
                        val daemon = client ?: return@composable
                        TerminalListScreen(
                            model = viewModel { TerminalListModel(daemon) },
                            bar = { SectionBar(Section.Terminals, onSelect = sections::show) },
                            onOpen = enterTerminal,
                            onUnpair = unpair,
                        )
                    }
                    composable<TasksRoute> {
                        val daemon = client ?: return@composable
                        TaskListScreen(
                            model = viewModel { TaskListModel(daemon) },
                            bar = { SectionBar(Section.Tasks, onSelect = sections::show) },
                            onOpen = { navigation.navigate(TaskRoute(it.path, it.branch)) },
                            onAgent = { navigation.navigate(TerminalRoute(it.id, it.agent)) },
                            onUnpair = unpair,
                        )
                    }
                    composable<ReviewRoute> {
                        val daemon = client ?: return@composable
                        ReviewScreen(
                            model = viewModel { ReviewModel(daemon, daemon) },
                            bar = { SectionBar(Section.Review, onSelect = sections::show) },
                            onOpen = { destination ->
                                when (destination) {
                                    is ReviewDestination.Terminal -> navigation.navigate(TerminalRoute(destination.id, "Review"))
                                    is ReviewDestination.Report -> navigation.navigate(ReviewRunRoute(destination.runId))
                                }
                            },
                            onUnpair = unpair,
                        )
                    }
                    composable<ReviewRunRoute> { entry ->
                        val daemon = client ?: return@composable
                        val route = entry.toRoute<ReviewRunRoute>()
                        RunScreen(
                            model = viewModel { RunModel(daemon, route.id) },
                            onBack = { navigation.popBackStack() },
                        )
                    }
                    composable<JiraRoute> {
                        val daemon = client ?: return@composable
                        JiraScreen(
                            model = viewModel { JiraModel(daemon) },
                            bar = { SectionBar(Section.Jira, onSelect = sections::show) },
                            onOpen = { account, key -> navigation.navigate(JiraIssueRoute(account, key)) },
                            onUnpair = unpair,
                        )
                    }
                    composable<JiraIssueRoute> { entry ->
                        val daemon = client ?: return@composable
                        val route = entry.toRoute<JiraIssueRoute>()
                        IssueScreen(
                            model = viewModel { IssueModel(daemon, route.account, route.key) },
                            key = route.key,
                            onBack = { navigation.popBackStack() },
                        )
                    }
                    composable<TaskRoute> { entry ->
                        val daemon = client ?: return@composable
                        val route = entry.toRoute<TaskRoute>()
                        TaskScreen(
                            title = taskName(route.branch),
                            terminals = viewModel { TerminalListModel(daemon, task = route.path) },
                            changes = viewModel { ChangesModel(daemon, task = route.path) },
                            agents = viewModel { AgentsModel(daemon, task = route.path) },
                            onBack = { navigation.popBackStack() },
                            onOpen = enterTerminal,
                            onUnpair = unpair,
                        )
                    }
                    composable<TerminalRoute> { entry ->
                        val daemon = client ?: return@composable
                        val route = entry.toRoute<TerminalRoute>()
                        TerminalScreen(
                            model = viewModel { TerminalSessionModel(route.id, route.title, connector = daemon, terminals = daemon) },
                            preferences = preferences,
                            onBack = { navigation.popBackStack() },
                        )
                    }
                }
            }
        }
    }
}

/** Switches between the sections: Terminals is the root and any other sits right over it,
 *  so going back from one lands on Terminals and switching does not stack screens. */
private class Sections(private val navigation: NavHostController) {
    fun show(section: Section) {
        when (section) {
            Section.Terminals -> navigation.popBackStack<TerminalsRoute>(inclusive = false)
            Section.Tasks -> over(TasksRoute)
            Section.Review -> over(ReviewRoute)
            Section.Jira -> over(JiraRoute)
        }
    }

    private fun over(route: Any) {
        navigation.navigate(route) {
            popUpTo<TerminalsRoute>()
            launchSingleTop = true
        }
    }
}
