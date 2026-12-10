package dev.bento.mobile.ui.tasks

import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.Task
import dev.bento.mobile.domain.TaskProject
import dev.bento.mobile.ui.FakeTasks
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.Problem
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain

@OptIn(ExperimentalCoroutinesApi::class)
class TaskListModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val bento = TaskProject(
        repo = "/u/bento",
        name = "bento",
        tasks = listOf(Task(path = "/u/bento", branch = "main", isMain = true, running = false, badges = emptyList())),
    )

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    @Test
    fun itListsEachProjectsTasksWhenAsked() = runTest(dispatcher) {
        val model = TaskListModel(FakeTasks(listOf(bento)))
        assertEquals(ListState.Loading, model.state.value)

        model.refresh()
        runCurrent()

        assertEquals(ListState.Listed(listOf(bento)), model.state.value)
    }

    @Test
    fun aFailureSaysWhy() = runTest(dispatcher) {
        val model = TaskListModel(FakeTasks().apply { failure = DaemonError.Unauthorized() })

        model.refresh()
        runCurrent()

        assertEquals(ListState.Failed(Problem.WrongToken), model.state.value)
    }
}
