package dev.bento.mobile.ui.tasks

import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.DiffLine
import dev.bento.mobile.domain.TaskChange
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
class ChangesModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val login = TaskChange(path = "src/login.ts", state = "unstaged", added = 1, removed = 1)
    private val added = DiffLine(kind = "added", newNo = 1, text = "const retries = 3")

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    @Test
    fun itListsTheTasksChangedFilesWhenAsked() = runTest(dispatcher) {
        val tasks = FakeTasks(changed = listOf(login))
        val model = ChangesModel(tasks, task = "/u/bento-login")

        model.refresh()
        runCurrent()

        assertEquals(ListState.Listed(listOf(login)), model.state.value)
        assertEquals(listOf("/u/bento-login"), tasks.askedChanges)
    }

    @Test
    fun aFailureSaysWhy() = runTest(dispatcher) {
        val model = ChangesModel(FakeTasks().apply { failure = DaemonError.Failed(404) }, task = "/u/gone")

        model.refresh()
        runCurrent()

        assertEquals(ListState.Failed(Problem.Failed), model.state.value)
    }

    @Test
    fun unfoldingAFileAsksForItsLinesAndFoldingItHidesThem() = runTest(dispatcher) {
        val tasks = FakeTasks(changed = listOf(login)).apply { diffs[login.path] = listOf(added) }
        val model = ChangesModel(tasks, task = "/u/bento-login")

        model.toggle(login.path)
        assertEquals(FileDiff.Loading, model.unfolded.value[login.path])
        runCurrent()
        assertEquals(FileDiff.Shown(listOf(added)), model.unfolded.value[login.path])

        model.toggle(login.path)
        assertEquals(null, model.unfolded.value[login.path])
        assertEquals(listOf(login.path), tasks.askedFiles)
    }

    @Test
    fun aFileWhoseLinesCannotBeHadSaysWhy() = runTest(dispatcher) {
        val model = ChangesModel(FakeTasks(changed = listOf(login)), task = "/u/bento-login")

        model.toggle(login.path)
        runCurrent()

        assertEquals(FileDiff.Failed(Problem.Failed), model.unfolded.value[login.path])
    }
}
