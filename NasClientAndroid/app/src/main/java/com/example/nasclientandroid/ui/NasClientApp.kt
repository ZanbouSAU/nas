package com.example.nasclientandroid.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import com.example.nasclientandroid.ui.screens.AuthenticationScreen
import com.example.nasclientandroid.ui.screens.HomeScreen
import com.example.nasclientandroid.ui.theme.GradientBackground

@Composable
fun NasClientApp(model: AppViewModel, state: AppUiState) {
    val snackbarHostState = remember { SnackbarHostState() }
    LaunchedEffect(model) {
        model.messages.collect(snackbarHostState::showSnackbar)
    }

    Scaffold(
        modifier = Modifier.fillMaxSize(),
        snackbarHost = { SnackbarHost(snackbarHostState) },
        containerColor = androidx.compose.ui.graphics.Color.Transparent,
    ) { padding ->
        GradientBackground(Modifier.fillMaxSize()) {
            when {
                !state.bootstrapped -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator()
                }
                state.session == null -> AuthenticationScreen(
                    model = model,
                    state = state,
                    contentPadding = padding,
                )
                else -> HomeScreen(
                    model = model,
                    state = state,
                    contentPadding = padding,
                )
            }
        }
    }
}
