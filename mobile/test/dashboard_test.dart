import 'package:app/api_client.dart';
import 'package:app/dashboard/dashboard.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('shows workflow status, latest run, and history access', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: DashboardPage(
          loadWorkflows: () async => const [
            WorkflowSummary(
              id: 'workflow-1',
              name: 'Inbox triage',
              enabled: true,
              version: 2,
              latestRunStatus: 'succeeded',
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Inbox triage'), findsOneWidget);
    expect(find.text('vdev'), findsOneWidget);
    expect(find.text('Version 2 · Active'), findsOneWidget);
    expect(find.textContaining('Version 2 · Active'), findsOneWidget);
    expect(find.textContaining('Latest run: Success'), findsOneWidget);
    expect(find.byTooltip('View history for Inbox triage'), findsOneWidget);
    expect(find.byType(FloatingActionButton), findsNothing);
    expect(find.byType(Switch), findsOneWidget);
  });

  testWidgets('opens run history and shows recent outcomes', (tester) async {
    var requestedWorkflowId = '';
    await tester.pumpWidget(
      MaterialApp(
        home: DashboardPage(
          loadWorkflows: () async => const [
            WorkflowSummary(
              id: 'workflow-1',
              name: 'Inbox triage',
              enabled: true,
              version: 2,
              latestRunStatus: 'no_action',
            ),
          ],
          loadWorkflowRuns: (id) async {
            requestedWorkflowId = id;
            return [
              WorkflowRun(
                id: 'run-1',
                status: 'failed',
                errorCode: 'step_failed',
                createdAt: DateTime.utc(2026, 12, 14, 10),
                startedAt: DateTime.utc(2026, 12, 14, 10, 1),
                finishedAt: DateTime.utc(2026, 12, 14, 10, 2),
              ),
            ];
          },
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.textContaining('Latest run: No action'), findsOneWidget);
    await tester.tap(find.byTooltip('View history for Inbox triage'));
    await tester.pumpAndSettle();

    expect(requestedWorkflowId, 'workflow-1');
    expect(find.text('Inbox triage history'), findsOneWidget);
    expect(find.text('Failed'), findsOneWidget);
    expect(find.textContaining('step_failed'), findsOneWidget);
  });

  testWidgets('updates the workflow enabled state after the API succeeds', (
    tester,
  ) async {
    var updatedId = '';
    var updatedEnabled = true;
    await tester.pumpWidget(
      MaterialApp(
        home: DashboardPage(
          loadWorkflows: () async => const [
            WorkflowSummary(
              id: 'workflow-1',
              name: 'Inbox triage',
              enabled: true,
              version: 2,
            ),
          ],
          setWorkflowEnabled: (id, enabled) async {
            updatedId = id;
            updatedEnabled = enabled;
          },
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();

    expect(updatedId, 'workflow-1');
    expect(updatedEnabled, isFalse);
    expect(find.textContaining('Version 2 · Disabled'), findsOneWidget);
  });

  testWidgets('keeps the workflow state and reports an update failure', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: DashboardPage(
          loadWorkflows: () async => const [
            WorkflowSummary(
              id: 'workflow-1',
              name: 'Inbox triage',
              enabled: true,
              version: 2,
            ),
          ],
          setWorkflowEnabled: (id, enabled) async {
            throw Exception('Request failed');
          },
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();

    expect(find.textContaining('Version 2 · Active'), findsOneWidget);
    expect(find.textContaining('Request failed'), findsOneWidget);
  });

  testWidgets('shows an empty state when no workflows exist', (tester) async {
    await tester.pumpWidget(
      MaterialApp(home: DashboardPage(loadWorkflows: () async => [])),
    );
    await tester.pumpAndSettle();

    expect(find.text('No workflows yet.'), findsOneWidget);
  });
}
