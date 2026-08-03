package com.example.nasclientandroid

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import org.junit.Rule
import org.junit.Test

class AppLaunchTest {
    @get:Rule
    val composeRule = createAndroidComposeRule<MainActivity>()

    @Test
    fun appStartsAndExposesThemeControl() {
        composeRule.waitUntil(timeoutMillis = 10_000) {
            composeRule.onAllNodes(hasContentDescription("切换亮暗主题"))
                .fetchSemanticsNodes().isNotEmpty()
        }

        composeRule.onNodeWithText("Nas Client", substring = true).assertExists()
        composeRule.onNode(hasContentDescription("切换亮暗主题")).assertExists()
    }
}
